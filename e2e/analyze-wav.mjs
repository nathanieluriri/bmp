// Analyse a WAV written by `bmp-cli hub --record`.
// Usage: node analyze-wav.mjs <file.wav>
import { readFileSync } from 'node:fs';

const path = process.argv[2];
if (!path) {
  console.error('usage: node analyze-wav.mjs <file.wav>');
  process.exit(2);
}
const buf = readFileSync(path);

let fmt = null;
let dataOff = -1;
let dataLen = 0;
let off = 12;
while (off + 8 <= buf.length) {
  const id = buf.toString('ascii', off, off + 4);
  const size = buf.readUInt32LE(off + 4);
  if (id === 'fmt ') {
    const tag = buf.readUInt16LE(off + 8);
    const cbSize = off + 26 <= buf.length ? buf.readUInt16LE(off + 24) : 0;
    // WAVE_FORMAT_EXTENSIBLE (0xFFFE) hides the real format in the SubFormat GUID,
    // whose first two bytes are the ordinary format tag (3 = IEEE float).
    const subTag = tag === 0xfffe && cbSize >= 22 ? buf.readUInt16LE(off + 32) : tag;
    fmt = {
      audioFormat: subTag,
      channels: buf.readUInt16LE(off + 10),
      rate: buf.readUInt32LE(off + 12),
      bits: buf.readUInt16LE(off + 22),
    };
  } else if (id === 'data') {
    dataOff = off + 8;
    dataLen = Math.min(size, buf.length - dataOff);
    break;
  }
  off += 8 + size + (size % 2);
}
if (!fmt || dataOff < 0) {
  console.error('not a readable WAV');
  process.exit(1);
}

const bytesPerSample = fmt.bits / 8;
const totalSamples = Math.floor(dataLen / bytesPerSample);
const frames = Math.floor(totalSamples / fmt.channels);
const mono = new Float64Array(frames);

for (let i = 0; i < frames; i++) {
  let acc = 0;
  for (let c = 0; c < fmt.channels; c++) {
    const p = dataOff + (i * fmt.channels + c) * bytesPerSample;
    let v;
    if (fmt.audioFormat === 3 && bytesPerSample === 4) v = buf.readFloatLE(p);
    else if (bytesPerSample === 2) v = buf.readInt16LE(p) / 32768;
    else if (bytesPerSample === 4) v = buf.readInt32LE(p) / 2147483648;
    else throw new Error(`unsupported sample format ${fmt.audioFormat}/${fmt.bits}`);
    acc += v;
  }
  mono[i] = acc / fmt.channels;
}

let peak = 0;
for (let i = 0; i < frames; i++) peak = Math.max(peak, Math.abs(mono[i]));

// 10 ms windows at the canonical 48 kHz block size.
const win = Math.round(fmt.rate / 100);
const winPeaks = [];
for (let start = 0; start + win <= frames; start += win) {
  let p = 0;
  for (let i = start; i < start + win; i++) p = Math.max(p, Math.abs(mono[i]));
  winPeaks.push(p);
}
const SILENT = 0.001;
const nonSilent = winPeaks.filter((p) => p > SILENT).length;
let firstActive = winPeaks.findIndex((p) => p > SILENT);
let lastActive = winPeaks.length - 1 - [...winPeaks].reverse().findIndex((p) => p > SILENT);
let gapsInside = 0;
let longestGap = 0;
let run = 0;
if (firstActive >= 0) {
  for (let i = firstActive; i <= lastActive; i++) {
    if (winPeaks[i] <= SILENT) {
      run++;
      longestGap = Math.max(longestGap, run);
    } else {
      if (run > 0) gapsInside++;
      run = 0;
    }
  }
}

// FFT over the most energetic 2^16-sample window, refined by parabolic interpolation.
function fft(re, im) {
  const n = re.length;
  for (let i = 1, j = 0; i < n; i++) {
    let bit = n >> 1;
    for (; j & bit; bit >>= 1) j ^= bit;
    j ^= bit;
    if (i < j) {
      [re[i], re[j]] = [re[j], re[i]];
      [im[i], im[j]] = [im[j], im[i]];
    }
  }
  for (let len = 2; len <= n; len <<= 1) {
    const ang = (-2 * Math.PI) / len;
    const wr = Math.cos(ang);
    const wi = Math.sin(ang);
    for (let i = 0; i < n; i += len) {
      let cr = 1;
      let ci = 0;
      for (let k = 0; k < len / 2; k++) {
        const ur = re[i + k];
        const ui = im[i + k];
        const vr = re[i + k + len / 2] * cr - im[i + k + len / 2] * ci;
        const vi = re[i + k + len / 2] * ci + im[i + k + len / 2] * cr;
        re[i + k] = ur + vr;
        im[i + k] = ui + vi;
        re[i + k + len / 2] = ur - vr;
        im[i + k + len / 2] = ui - vi;
        const ncr = cr * wr - ci * wi;
        ci = cr * wi + ci * wr;
        cr = ncr;
      }
    }
  }
}

let dominant = null;
if (firstActive >= 0) {
  const N = 65536;
  let start = Math.max(0, firstActive * win + win);
  if (start + N > frames) start = Math.max(0, frames - N);
  if (start + N <= frames) {
    const re = new Float64Array(N);
    const im = new Float64Array(N);
    for (let i = 0; i < N; i++) {
      const hann = 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (N - 1));
      re[i] = mono[start + i] * hann;
    }
    fft(re, im);
    const mag = new Float64Array(N / 2);
    let best = 0;
    let bestBin = 0;
    for (let b = 1; b < N / 2; b++) {
      mag[b] = Math.hypot(re[b], im[b]);
      if (mag[b] > best) {
        best = mag[b];
        bestBin = b;
      }
    }
    const a = mag[bestBin - 1] ?? 0;
    const b2 = mag[bestBin];
    const c = mag[bestBin + 1] ?? 0;
    const delta = a + c !== 0 ? (0.5 * (a - c)) / (a - 2 * b2 + c) : 0;
    const freq = ((bestBin + delta) * fmt.rate) / N;
    const energyAt = (f) => {
      const bin = Math.round((f * N) / fmt.rate);
      return Math.round(mag[bin] ?? 0);
    };
    dominant = {
      hz: freq,
      binEnergy: Math.round(best),
      energy220: energyAt(220),
      energy440: energyAt(440),
      energy880: energyAt(880),
    };
  }
}

console.log(JSON.stringify({
  file: path,
  format: `${fmt.rate} Hz, ${fmt.channels} ch, ${fmt.bits}-bit, audioFormat ${fmt.audioFormat}`,
  frames,
  seconds: +(frames / fmt.rate).toFixed(3),
  peak: +peak.toFixed(4),
  windows10ms: winPeaks.length,
  nonSilentWindows: nonSilent,
  activeRegionSeconds: firstActive >= 0
    ? [+(firstActive / 100).toFixed(2), +((lastActive + 1) / 100).toFixed(2)]
    : null,
  silentGapsInsideActiveRegion: gapsInside,
  longestGapMs: longestGap * 10,
  dominant,
}, null, 2));
