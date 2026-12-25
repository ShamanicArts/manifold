//! Alignment at explicit host output boundaries. Musical delay is deliberately
//! absent here. Only processing latency reported by each path participates.

use super::*;
use std::collections::BTreeMap;

type Route = Option<(usize, usize, usize)>;

pub(crate) struct OutputPdc {
    // Indices of bound lanes only. A group can span multiple host buses.
    groups: Vec<Vec<usize>>,
    pub(super) rings: Vec<Option<DelayAligner>>,
}

impl OutputPdc {
    pub(super) fn prepare(
        layout: &IoLayout,
        routes: &[Route],
        groups: Option<&[Option<usize>]>,
        latencies: &[usize],
        max_frames: usize,
        limits: CompileLimits,
        bytes: &mut usize,
    ) -> Result<Self, GraphError> {
        if groups.is_some_and(|g| g.len() != layout.outputs.len()) {
            return Err(GraphError::InvalidIo("output group count"));
        }
        let mut lanes = BTreeMap::<usize, Vec<usize>>::new();
        let mut offset = 0;
        for (bus, desc) in layout.outputs.iter().enumerate() {
            let end = offset + desc.channels;
            if let Some(group) = groups.map_or(Some(bus), |g| g[bus]) {
                let members = lanes.entry(group).or_default();
                members.extend((offset..end).filter(|&lane| routes[lane].is_some()));
            }
            offset = end;
        }
        let groups = lanes
            .into_values()
            .filter(|g| g.len() > 1)
            .collect::<Vec<_>>();
        let mut rings: Vec<_> = (0..routes.len()).map(|_| None).collect();
        for (lane, delay) in Self::delays(&groups, routes, latencies) {
            if delay > 0 {
                rings[lane] = Some(DelayAligner::prepare(1, delay, max_frames, limits, bytes)?);
            }
        }
        Ok(Self { groups, rings })
    }

    // Only bound lanes enter groups. Patches can reorder the source indices
    // but cannot remove an output binding from a compiled layout.
    fn delays<'a>(
        groups: &'a [Vec<usize>],
        routes: &'a [Route],
        latencies: &'a [usize],
    ) -> impl Iterator<Item = (usize, usize)> + 'a {
        let latency = move |lane: usize| latencies[routes[lane].unwrap().0];
        groups.iter().flat_map(move |group| {
            let latest = group.iter().copied().map(latency).max().unwrap_or(0);
            group
                .iter()
                .map(move |&lane| (lane, latest - latency(lane)))
        })
    }

    pub(super) fn fits(&self, routes: &[Route], latencies: &[usize]) -> bool {
        Self::delays(&self.groups, routes, latencies).all(|(lane, delay)| {
            delay == 0
                || self.rings[lane]
                    .as_ref()
                    .is_some_and(|ring| delay <= ring.max_delay())
        })
    }

    pub(super) fn commit(&mut self, routes: &[Route], latencies: &[usize]) {
        for (lane, delay) in Self::delays(&self.groups, routes, latencies) {
            if let Some(ring) = &mut self.rings[lane] {
                let ok = ring.set_delay(delay);
                debug_assert!(ok);
            }
        }
    }

    pub(super) fn tail(&self, routes: &[Route], path_tail: &[u64]) -> u64 {
        self.rings
            .iter()
            .zip(routes)
            .filter_map(|(ring, &route)| {
                let (node, _, _) = route?;
                Some(path_tail[node].saturating_add(ring.as_ref()?.delay as u64))
            })
            .max()
            .unwrap_or(0)
    }
}

impl DelayAligner {
    /// Charge all aligners, including final output lanes, to one plan budget.
    pub(super) fn prepare(
        channels: usize,
        delay: usize,
        max_frames: usize,
        limits: CompileLimits,
        bytes: &mut usize,
    ) -> Result<Self, GraphError> {
        let required_bytes = Self::required_bytes(channels, delay, max_frames)
            .and_then(|extra| bytes.checked_add(extra))
            .ok_or(GraphError::ResourceSizeOverflow)?;
        if let Some(limit_bytes) = limits.max_pdc_bytes
            && required_bytes > limit_bytes
        {
            return Err(GraphError::PdcBudgetExceeded {
                required_bytes,
                limit_bytes,
            });
        }
        *bytes = required_bytes;
        Ok(Self::new(channels, delay, max_frames))
    }
}
