export const format = value => String(Number(value.toPrecision(4)));

function surface(canvas, times, left, top = 14) {
  const width = canvas.clientWidth;
  const height = canvas.clientHeight;
  const scale = window.devicePixelRatio || 1;
  canvas.width = width * scale;
  canvas.height = height * scale;
  const ctx = canvas.getContext("2d");
  ctx.scale(scale, scale);
  ctx.font = "12px \"Public Sans\", system-ui";
  ctx.fillStyle = "#4a5157";
  const bottom = height - 46;
  const right = width - 18;
  const x = t => left + (t - times[0]) / (times.at(-1) - times[0]) * (right - left);
  ctx.textAlign = "center";
  const ticks = Math.min(times.length - 1, width < 450 ? 4 : 8);
  for (let i = 0; i <= ticks; i++) {
    const index = Math.round(i * (times.length - 1) / ticks);
    const t = times[index];
    ctx.fillText(format(t), x(t), bottom + 19);
  }
  ctx.fillText("Time", (left + right) / 2, height - 3);
  ctx.textAlign = "right";
  return { ctx, left, right, bottom, top, x };
}

export function plot(canvas, { paths, times, mean, variance, model }, state, count) {
  const center = mean.map(row => row[state]);
  const sd = variance.map(row => Math.sqrt(row[state]));
  const upper = center.map((v, i) => v + sd[i]);
  const lower = center.map((v, i) => v - sd[i]);
  const sample = paths.slice(0, count).map(path => path.map(row => row[state]));
  let min = Infinity;
  let max = -Infinity;
  for (const series of [lower, upper, ...sample]) {
    for (const v of series) {
      min = Math.min(min, v);
      max = Math.max(max, v);
    }
  }
  if (min === max) { min -= 1; max += 1; }
  const ideal = (max - min) / 5;
  const unit = 10 ** Math.floor(Math.log10(ideal));
  const step = [1, 2, 2.5, 5, 10].find(v => v * unit >= ideal) * unit;
  const first = Math.floor(min / step);
  const last = Math.ceil(max / step);
  min = first * step;
  max = last * step;
  const labels = Array.from({ length: last - first + 1 }, (_, i) => format((first + i) * step));
  const pad = Math.max(40, 12 + Math.max(...labels.map(v => v.length)) * 7);
  const { ctx, left, right, bottom, top, x } = surface(canvas, times, pad);
  const y = v => bottom - (v - min) / (max - min) * (bottom - top);
  labels.forEach((value, i) => {
    const py = bottom - (bottom - top) * i / (labels.length - 1);
    ctx.fillStyle = "#e6e8ea";
    ctx.fillRect(left, py, right - left, 1);
    ctx.fillStyle = "#4a5157";
    ctx.fillText(value, left - 8, py + 4);
  });

  function trace(values, reverse = false) {
    for (let j = 0; j < times.length; j++) {
      const i = reverse ? times.length - 1 - j : j;
      ctx.lineTo(x(times[i]), y(values[i]));
    }
  }
  ctx.beginPath();
  trace(upper);
  trace(lower, true);
  ctx.fillStyle = "#f9e3da";
  ctx.fill();
  ctx.lineJoin = "round";
  ctx.strokeStyle = "#336ea55c";
  for (const series of sample) {
    ctx.beginPath();
    trace(series);
    ctx.stroke();
  }
  ctx.beginPath();
  trace(center);
  ctx.lineWidth = 2.8;
  ctx.strokeStyle = "#d2462a";
  ctx.stroke();
  canvas.ariaLabel = `${model.state_ids[state]} from time ${times[0]} to ${times.at(-1)}. Mean starts at ${format(center[0])} and ends at ${format(center.at(-1))}.`;
}

export function heatmap(canvas, { times, mean }) {
  const { ctx, left, right, top, bottom } = surface(canvas, times, 40, 26);
  let min = Infinity;
  let max = -Infinity;
  for (const row of mean) {
    min = Math.min(min, ...row);
    max = Math.max(max, ...row);
  }
  const cellH = (bottom - top) / mean[0].length;
  const cellW = (right - left) / mean.length;
  mean.forEach((row, i) => row.forEach((v, j) => {
    const ratio = (v - min) / (max - min || 1);
    ctx.fillStyle = `hsl(${204 + 14 * ratio} 62% ${94 - 70 * ratio}%)`;
    ctx.fillRect(left + i * cellW, top + j * cellH, cellW + 0.5, cellH + 0.5);
  }));
  ctx.fillStyle = "#4a5157";
  ctx.fillText("0", left - 8, top + 8);
  ctx.fillText(mean[0].length - 1, left - 8, bottom);
  const text = `Light ${format(min)} to dark ${format(max)}`;
  ctx.fillText(text, right, 14);
  canvas.ariaLabel = `Mean over time for ${mean[0].length} elements, first element at top. ${text}.`;
}
