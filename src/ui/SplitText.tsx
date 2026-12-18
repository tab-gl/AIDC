import { Fragment, type ReactNode } from "react";
import { motion } from "motion/react";
import { useReducedMotion } from "../lib/prefs";

/**
 * Per-character reveal, adapted from ReactBits' Split Text
 * (reactbits.dev/components/split-text). Upstream animates a blur/translate on every
 * character; this port keeps the stagger and the character-level `aria-hidden` treatment
 * (the whole phrase is exposed as one accessible name) and runs on motion.dev so it honours
 * the console's saved reduced-motion preference.
 */

type SplitTextProps = {
  text: string;
  className?: string;
  /** Milliseconds before the first character starts moving. */
  delay?: number;
  /** Milliseconds between characters. */
  stagger?: number;
  /** Reveal only when scrolled into view (default) or immediately. */
  inView?: boolean;
  children?: ReactNode;
};

export function SplitText({ text, className, delay = 0, stagger = 26, inView = true, children }: SplitTextProps) {
  const reducedMotion = useReducedMotion();
  const characters = Array.from(text);
  // The phrase's resting frame. Reduced motion never leaves it: `initial` is `false`, so
  // there is no hidden state to animate out of and no per-character work at all.
  const resting = { opacity: 1, y: 0, filter: "blur(0px)" };
  const initial = reducedMotion
    ? false
    : { opacity: 0, y: 10, filter: "blur(6px)" };

  return (
    <span className={["split-text", className].filter(Boolean).join(" ")} aria-label={text}>
      {characters.map((character, index) => (
        <Fragment key={`${character}-${index}`}>
          <motion.span
            aria-hidden="true"
            className="split-text-char"
            initial={initial}
            whileInView={inView ? resting : undefined}
            animate={inView ? undefined : resting}
            viewport={inView ? { once: true, margin: "0px 0px -8% 0px" } : undefined}
            transition={{ duration: 0.5, delay: (delay + index * stagger) / 1000, ease: [0.22, 1, 0.36, 1] }}
          >
            {character === " " ? "\u00A0" : character}
          </motion.span>
        </Fragment>
      ))}
      {children}
    </span>
  );
}
