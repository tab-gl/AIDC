import type { CSSProperties } from "react";

/**
 * Animated grid backdrop, adapted from ReactBits' Animated Grid
 * (reactbits.dev/backgrounds/animated-grid). Upstream redraws an SVG pattern on a timer;
 * this port is a pure-CSS layer (two repeating gradients plus a drifting radial mask), so it
 * costs no JavaScript frames and composes on the GPU. Colour and cell size are inherited
 * from the surrounding surface through the `--animated-grid-*` custom properties.
 */

type AnimatedGridProps = {
  className?: string;
  /** Cell edge in pixels. Defaults to the `--animated-grid-cell` value (44px). */
  cell?: number;
  /** Animation duration in seconds. Set to 0 (or `reduceMotion`) to freeze the drift. */
  duration?: number;
  /** Pixel inset of the fade around the edges. Defaults to 0 (no fade). */
  fade?: number;
  style?: CSSProperties;
};

export function AnimatedGrid({ className, cell, duration, fade, style }: AnimatedGridProps) {
  const custom: CSSProperties = {
    ...(cell ? { "--animated-grid-cell": `${cell}px` } : {}),
    ...(duration !== undefined ? { "--animated-grid-duration": `${duration}s` } : {}),
    ...(fade ? { "--animated-grid-fade": `${fade}px` } : {}),
    ...style
  };
  return <div aria-hidden="true" className={["animated-grid", className].filter(Boolean).join(" ")} style={custom} />;
}
