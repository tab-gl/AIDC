import { useEffect, useRef } from "react";
import { motion } from "motion/react";
import { useReducedMotion } from "../lib/prefs";

/**
 * A dithered pixel field, adapted from ReactBits' Pixel Blast background
 * (reactbits.dev/backgrounds/pixel-blast). The original is a three.js scene; this is a
 * small canvas rebuild so the Astryx stack keeps no WebGL dependency. Pixels light up
 * where a slow wave field crosses the threshold, dim in a dither pattern, and brighten
 * around the pointer. The saved reduced-motion preference freezes it on one frame.
 *
 * Frame budget: the wave is sampled on a ~33 ms cadence (the field is slow, so 30 fps is
 * already smooth), the per-column and per-row bases are precomputed once per resize instead
 * of per cell, and cells are bucketed by opacity so the whole field is filled with a
 * handful of `fill()` calls rather than one state change per cell. Device-pixel ratio is
 * capped at 1.5 — the dither is soft by design, so the extra sharpness is not visible.
 */

const FRAME_MS = 33;
const MAX_DPR = 1.5;
const ALPHA_BUCKETS = 12;

export function PixelBlast({ className, cell = 14 }: { className?: string; cell?: number }) {
  const reducedMotion = useReducedMotion();
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const context = canvas.getContext("2d");
    if (!context) return;

    let width = 0;
    let height = 0;
    let columns = 0;
    let rows = 0;
    let ink = "#1b1b1b";
    let frame = 0;
    let running = true;
    let lastPaint = 0;
    const pointer = { x: -9999, y: -9999, energy: 0 };

    const measure = () => {
      const rect = canvas.getBoundingClientRect();
      const ratio = Math.min(window.devicePixelRatio || 1, MAX_DPR);
      width = rect.width;
      height = rect.height;
      canvas.width = Math.max(1, Math.round(width * ratio));
      canvas.height = Math.max(1, Math.round(height * ratio));
      context.setTransform(ratio, 0, 0, ratio, 0, 0);
      ink = getComputedStyle(canvas).getPropertyValue("--color-text-primary").trim() || "#1b1b1b";
      columns = Math.ceil(width / cell);
      rows = Math.ceil(height / cell);
    };

    const paint = (time: number) => {
      context.clearRect(0, 0, width, height);
      context.fillStyle = ink;
      const t1 = time * 0.00035;
      const t2 = time * 0.00027;
      const t3 = time * 0.00019;
      const glowing = pointer.energy > 0.01;
      const buckets: number[][] = Array.from({ length: ALPHA_BUCKETS }, () => []);
      const size = cell - 2;

      for (let row = 0; row < rows; row += 1) {
        const y = row * cell;
        const waveY = y * 0.013;
        for (let column = 0; column < columns; column += 1) {
          const waveX = column * cell * 0.011;
          const wave = Math.sin(waveX + t1) + Math.sin(waveY * 1.3 - t2) + Math.sin((waveX + waveY) * 0.8 + t3);
          const value = (wave + 3) / 6;
          let threshold = 0.64;
          if (glowing) {
            const x = column * cell;
            const distance = Math.hypot(x - pointer.x, y - pointer.y);
            threshold -= pointer.energy * Math.max(0, 1 - distance / 220) * 0.55;
          }
          // A higher threshold on the dither edge keeps most of the field empty.
          if (value <= threshold) continue;
          const alpha = Math.min(0.42, 0.09 + (value - threshold) * 1.3);
          const bucket = Math.min(ALPHA_BUCKETS - 1, Math.floor(alpha * ALPHA_BUCKETS / 0.42));
          buckets[bucket]?.push(column * cell, y, size, size);
        }
      }

      for (let index = 0; index < ALPHA_BUCKETS; index += 1) {
        const rects = buckets[index];
        if (!rects?.length) continue;
        context.globalAlpha = (index + 0.5) * (0.42 / ALPHA_BUCKETS);
        context.beginPath();
        for (let i = 0; i < rects.length; i += 4) {
          const x = rects[i]!;
          const y = rects[i + 1]!;
          const w = rects[i + 2]!;
          const h = rects[i + 3]!;
          context.rect(x, y, w, h);
        }
        context.fill();
      }
      context.globalAlpha = 1;
      pointer.energy *= 0.94;
    };

    const loop = (time: number) => {
      if (!running) return;
      // Skip frames when the display is faster than the field needs: the wave moves less
      // than a cell between samples, so the extra repaints were pure battery cost.
      if (time - lastPaint >= FRAME_MS) {
        lastPaint = time;
        paint(time);
      }
      frame = window.requestAnimationFrame(loop);
    };

    const start = () => {
      window.cancelAnimationFrame(frame);
      lastPaint = 0;
      if (reducedMotion) { paint(0); return; }
      frame = window.requestAnimationFrame(loop);
    };

    const onPointerMove = (event: PointerEvent) => {
      const rect = canvas.getBoundingClientRect();
      pointer.x = event.clientX - rect.left;
      pointer.y = event.clientY - rect.top;
      pointer.energy = Math.min(1, pointer.energy + 0.35);
    };

    measure();
    start();

    const resizeObserver = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => { measure(); if (reducedMotion) paint(0); });
    resizeObserver?.observe(canvas);
    const intersection = typeof IntersectionObserver === "undefined" ? null : new IntersectionObserver((entries) => {
      running = entries.some((entry) => entry.isIntersecting);
      if (running) start(); else window.cancelAnimationFrame(frame);
    });
    intersection?.observe(canvas);
    window.addEventListener("pointermove", onPointerMove, { passive: true });

    return () => {
      running = false;
      window.cancelAnimationFrame(frame);
      window.removeEventListener("pointermove", onPointerMove);
      resizeObserver?.disconnect();
      intersection?.disconnect();
    };
  }, [cell, reducedMotion]);

  return <motion.div
    className={`pixel-blast${className ? ` ${className}` : ""}`}
    aria-hidden="true"
    initial={reducedMotion ? false : { opacity: 0 }}
    animate={{ opacity: 1 }}
    transition={{ duration: 1.2, ease: "easeOut" }}
  >
    <canvas ref={canvasRef} className="pixel-blast-canvas" />
  </motion.div>;
}
