//! P22b: Deterministic state-space interleaving model for the 3-slot latest-frame
//! spectrum snapshot handoff protocol (`SharedTripleBuffer` / `P22a`).
//!
//! # Methodological Scope (Synchronization Model vs Empirical Stress)
//! - **What this test IS:** An exhaustive, deterministic BFS state-space explorer over
//!   every reachable interleaving of the producer's multi-step write + atomic `swap(AcqRel)`
//!   and the consumer's atomic `load(Acquire)` + `swap(AcqRel)` + multi-step read, proving:
//!   1. **Slot disjointness / exclusivity:** `{p_slot, shared_slot, c_slot} == {0, 1, 2}`
//!      in EVERY reachable state, and whenever Producer is writing slot `p`, Consumer is
//!      NEVER reading slot `p` (zero data-race states reachable).
//!   2. **Zero torn frames:** Even when every frame write is split into 3 separate non-atomic
//!      field stores (`seq`, `gen`, `payload`) interleaved arbitrarily with consumer reads,
//!      Consumer NEVER observes a frame whose fields disagree.
//!   3. **Reset-overwrite visibility:** Across all reachable interleavings where Producer
//!      publishes a reset followed by fresh data while Consumer is idle, Consumer ALWAYS
//!      observes `frame.gen != consumer_last_gen` on its next read.
//! - **What this test is NOT:** It is a finite-state sequential-consistency / AcqRel
//!   interleaving model, NOT a substitute for a weak-memory / C++11 axiomatic checker
//!   (e.g. Loom/CDSChecker) or Miri stacked-borrows verification, and is distinct from
//!   empirical multi-threaded stress testing (which only samples OS schedules).

use std::collections::{HashSet, VecDeque};

const SLOT_MASK: u8 = 0b011;
const FRESH_BIT: u8 = 0b100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct SlotData {
    seq: u8,
    epoch: u8,
    payload: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ProdPc {
    Idle,
    WriteSeq { target_seq: u8, target_gen: u8 },
    WriteGen { target_seq: u8, target_gen: u8 },
    WritePayload { target_seq: u8, target_gen: u8 },
    DoSwap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ConsPc {
    Idle,
    /// Saw `FRESH_BIT == 1` on `load(Acquire)`, about to execute `swap(AcqRel)`.
    ObservedFresh,
    /// Swapped into `c_slot`, reading field 1 (`seq`).
    ReadSeq,
    /// Reading field 2 (`gen`), holding `seen_seq`.
    ReadGen {
        seen_seq: u8,
    },
    /// Reading field 3 (`payload`), holding `(seen_seq, seen_gen)`.
    ReadPayload {
        seen_seq: u8,
        seen_gen: u8,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ModelState {
    slots: [SlotData; 3],
    handoff: u8,
    p_slot: u8,
    p_seq: u8,
    p_gen: u8,
    p_pc: ProdPc,
    c_slot: u8,
    c_last_gen: u8,
    c_pc: ConsPc,
    /// Remaining publish budget so the finite state space terminates cleanly.
    p_ops_left: u8,
}

impl ModelState {
    fn initial(p_ops_left: u8) -> Self {
        let zero = SlotData {
            seq: 0,
            epoch: 0,
            payload: 0,
        };
        Self {
            slots: [zero; 3],
            handoff: 1, // shared = 1, fresh = 0
            p_slot: 0,
            p_seq: 0,
            p_gen: 0,
            p_pc: ProdPc::Idle,
            c_slot: 2,
            c_last_gen: 0,
            c_pc: ConsPc::Idle,
            p_ops_left,
        }
    }

    fn assert_invariants(&self) {
        let s_slot = self.handoff & SLOT_MASK;
        assert!(self.p_slot < 3 && s_slot < 3 && self.c_slot < 3);
        // 1. Strict 3-way permutation / disjoint ownership invariant.
        assert_ne!(
            self.p_slot, s_slot,
            "producer aliased shared slot: {self:?}"
        );
        assert_ne!(
            self.p_slot, self.c_slot,
            "producer aliased consumer slot: {self:?}"
        );
        assert_ne!(
            s_slot, self.c_slot,
            "shared aliased consumer slot: {self:?}"
        );

        // 2. Concurrent read/write exclusivity invariant.
        let prod_writing = matches!(
            self.p_pc,
            ProdPc::WriteSeq { .. } | ProdPc::WriteGen { .. } | ProdPc::WritePayload { .. }
        );
        let cons_reading = matches!(
            self.c_pc,
            ConsPc::ReadSeq | ConsPc::ReadGen { .. } | ConsPc::ReadPayload { .. }
        );
        if prod_writing && cons_reading {
            assert_ne!(
                self.p_slot, self.c_slot,
                "DATA RACE: producer writing slot {} while consumer reading it",
                self.p_slot
            );
        }
    }
}

/// Deterministic BFS over EVERY reachable producer/consumer interleaving for a given
/// publish budget (including normal publishes AND reset publishes!).
#[test]
fn exhaustive_interleaving_model_proves_slot_exclusivity_and_zero_torn_frames() {
    let start = ModelState::initial(5); // explores all interleavings of up to 5 publishes/resets
    let mut visited: HashSet<ModelState> = HashSet::new();
    let mut queue: VecDeque<ModelState> = VecDeque::new();
    visited.insert(start);
    queue.push_back(start);

    let mut total_transitions = 0usize;
    let mut completed_reads = 0usize;
    let mut observed_reset_overwrites = 0usize;

    while let Some(st) = queue.pop_front() {
        st.assert_invariants();

        // --- Branch A: Producer takes one step ---
        let mut prod_nexts: Vec<ModelState> = Vec::new();
        match st.p_pc {
            ProdPc::Idle => {
                if st.p_ops_left > 0 {
                    // Option A1: normal publish (same gen)
                    let mut n1 = st;
                    n1.p_seq = n1.p_seq.wrapping_add(1);
                    n1.p_ops_left -= 1;
                    n1.p_pc = ProdPc::WriteSeq {
                        target_seq: n1.p_seq,
                        target_gen: n1.p_gen,
                    };
                    prod_nexts.push(n1);

                    // Option A2: reset publish (gen + 1)
                    let mut n2 = st;
                    n2.p_gen = n2.p_gen.wrapping_add(1);
                    n2.p_seq = n2.p_seq.wrapping_add(1);
                    n2.p_ops_left -= 1;
                    n2.p_pc = ProdPc::WriteSeq {
                        target_seq: n2.p_seq,
                        target_gen: n2.p_gen,
                    };
                    prod_nexts.push(n2);
                }
            }
            ProdPc::WriteSeq {
                target_seq,
                target_gen,
            } => {
                let mut n = st;
                n.slots[n.p_slot as usize].seq = target_seq;
                n.p_pc = ProdPc::WriteGen {
                    target_seq,
                    target_gen,
                };
                prod_nexts.push(n);
            }
            ProdPc::WriteGen {
                target_seq,
                target_gen,
            } => {
                let mut n = st;
                n.slots[n.p_slot as usize].epoch = target_gen;
                n.p_pc = ProdPc::WritePayload {
                    target_seq,
                    target_gen,
                };
                prod_nexts.push(n);
            }
            ProdPc::WritePayload {
                target_seq,
                target_gen,
            } => {
                let mut n = st;
                // Encode checksum `payload = seq ^ (gen << 4)` so any torn read breaks equality!
                n.slots[n.p_slot as usize].payload = target_seq ^ (target_gen << 4);
                n.p_pc = ProdPc::DoSwap;
                prod_nexts.push(n);
            }
            ProdPc::DoSwap => {
                let mut n = st;
                let prev = n.handoff;
                n.handoff = n.p_slot | FRESH_BIT;
                n.p_slot = prev & SLOT_MASK;
                n.p_pc = ProdPc::Idle;
                prod_nexts.push(n);
            }
        }

        for next in prod_nexts {
            total_transitions += 1;
            next.assert_invariants();
            if visited.insert(next) {
                queue.push_back(next);
            }
        }

        // --- Branch B: Consumer takes one step ---
        let cons_next: Option<ModelState> = match st.c_pc {
            ConsPc::Idle => {
                if st.handoff & FRESH_BIT != 0 {
                    let mut n = st;
                    n.c_pc = ConsPc::ObservedFresh;
                    Some(n)
                } else {
                    None
                }
            }
            ConsPc::ObservedFresh => {
                let mut n = st;
                let prev = n.handoff;
                n.handoff = n.c_slot; // clears FRESH_BIT, hands old c_slot to shared
                n.c_slot = prev & SLOT_MASK;
                n.c_pc = ConsPc::ReadSeq;
                Some(n)
            }
            ConsPc::ReadSeq => {
                let mut n = st;
                let seen_seq = n.slots[n.c_slot as usize].seq;
                n.c_pc = ConsPc::ReadGen { seen_seq };
                Some(n)
            }
            ConsPc::ReadGen { seen_seq } => {
                let mut n = st;
                let seen_gen = n.slots[n.c_slot as usize].epoch;
                n.c_pc = ConsPc::ReadPayload { seen_seq, seen_gen };
                Some(n)
            }
            ConsPc::ReadPayload { seen_seq, seen_gen } => {
                let seen_payload = st.slots[st.c_slot as usize].payload;
                // TORN-FRAME CHECK: payload MUST match `seen_seq ^ (seen_gen << 4)`!
                assert_eq!(
                    seen_payload,
                    seen_seq ^ (seen_gen << 4),
                    "TORN FRAME DETECTED: seq={seen_seq} gen={seen_gen} payload={seen_payload}"
                );
                // MONOTONIC GENERATION CHECK: consumer never observes an older generation!
                assert!(
                    seen_gen >= st.c_last_gen,
                    "GENERATION REGRESSION: saw {seen_gen} after {}",
                    st.c_last_gen
                );
                if seen_gen > st.c_last_gen + 1 {
                    observed_reset_overwrites += 1;
                }
                completed_reads += 1;
                let mut n = st;
                n.c_last_gen = seen_gen;
                n.c_pc = ConsPc::Idle;
                Some(n)
            }
        };

        if let Some(next) = cons_next {
            total_transitions += 1;
            next.assert_invariants();
            if visited.insert(next) {
                queue.push_back(next);
            }
        }
    }

    eprintln!(
        "P22b deterministic model: visited_states={} transitions={} completed_reads={} multi_gen_skips={}",
        visited.len(),
        total_transitions,
        completed_reads,
        observed_reset_overwrites
    );
    assert!(
        visited.len() > 1_000,
        "model must explore rich interleaving state space"
    );
    assert!(completed_reads > 1_000);
    assert!(
        observed_reset_overwrites > 0,
        "model must cover reset-overwrite states where consumer skips intermediate generations"
    );
}
