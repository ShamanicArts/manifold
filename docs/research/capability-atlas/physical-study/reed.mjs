// O17. Dimensionless pressure (one = reed closure) and unit bore impedance.
// Delay buffers hold the forward and backward travelling waves in a cylindrical bore.
export class ReedBore {
  constructor({
    sampleRate = 48000,
    length = 66,
    ventAt = Math.round(length / 3),
    loss = 0.995,
    radiation = 0.965,
    cutoff = 4000,
  } = {}) {
    this.rate = sampleRate;
    if (!(length > ventAt && ventAt > 0)) throw Error('invalid vent position');
    this.a = new Float64Array(ventAt);
    this.b = new Float64Array(ventAt);
    this.c = new Float64Array(length - ventAt);
    this.d = new Float64Array(length - ventAt);
    this.loss = loss;
    this.reflection = radiation;
    this.alpha = 1 - Math.exp((-2 * Math.PI * cutoff) / sampleRate);
    this.residual = 0;
    this.powerError = 0;
    this.reset();
  }
  reset() {
    this.i = 0;
    this.j = 0;
    this.low = 0;
    this.a.fill(0);
    this.b.fill(0);
    this.c.fill(0);
    this.d.fill(0);
  }
  tick(pressure, aperture, vent) {
    const i = this.i,
      j = this.j;
    const incoming = this.b[i];
    const incident = pressure - 2 * incoming;
    // For aperture < 1, delta+flow(delta) is strictly increasing up to closure.
    let delta = incident;
    this.closed = incident >= 1;
    if (!this.closed && aperture > 0) {
      let lo = Math.min(0, incident),
        hi = Math.max(0, incident);
      for (let k = 0; k < 30; k++) {
        delta = (lo + hi) * 0.5;
        const u = aperture * (1 - delta) * Math.sign(delta) * Math.sqrt(Math.abs(delta));
        if (delta + u > incident) hi = delta;
        else lo = delta;
      }
      const u = aperture * (1 - delta) * Math.sign(delta) * Math.sqrt(Math.abs(delta));
      this.residual = Math.max(this.residual, Math.abs(delta + u - incident));
    }
    const mouth = pressure - delta;
    const u = this.a[i],
      v = this.d[j],
      bell = this.c[j];
    const p = (2 * (u + v)) / (2 + vent);
    const left = p - u,
      right = p - v;
    this.powerError = Math.max(
      this.powerError,
      Math.abs(u * u + v * v - left * left - right * right - vent * p * p),
    );
    this.low += this.alpha * (bell - this.low);
    this.a[i] = (mouth - incoming) * this.loss;
    this.b[i] = left * this.loss;
    this.c[j] = right * this.loss;
    this.d[j] = -this.low * this.reflection * this.loss;
    if (++this.i === this.a.length) this.i = 0;
    if (++this.j === this.c.length) this.j = 0;
    return mouth;
  }
}
