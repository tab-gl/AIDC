import { useCallback, useState, type ButtonHTMLAttributes, type MouseEvent, type ReactNode } from "react";
import { Icon } from "./Icon";

/**
 * Accessible alert, adapted from Componentry's `Alert` / `Alert.Close`
 * (componentry.design/components/alert, MIT — see THIRD-PARTY-NOTICES.md).
 *
 * Upstream is a zero-runtime component: it renders a `role="alert"` container, mirrors the
 * title into a screen-reader-only span, and unmounts the content once it is deactivated
 * (`mounted="visible"`). This port keeps those semantics and reuses the console's own
 * tokens and Solar glyphs instead of Componentry's `C9Y-*` stylesheet, so it matches the
 * rest of the surface without pulling a second design system into the bundle.
 */

export type AlertColor = "primary" | "success" | "warning" | "critical";

export type AlertProps = {
  children: ReactNode;
  /** Screen-reader-only headline. Defaults to "<color> alert". */
  ariaTitle?: string;
  color?: AlertColor;
  /** Renders a dismiss button and hides the content once deactivated. */
  dismissible?: boolean;
  /**
   * `visible` (default) removes the content from the tree once deactivated, so a dismissed
   * banner is not still read by assistive technology. `always` keeps it mounted but hidden.
   */
  mounted?: "always" | "visible";
  /** Controlled active state. Omit to manage it internally. */
  active?: boolean;
  defaultActive?: boolean;
  /** Called after the internal state flips, or immediately for a controlled alert. */
  deactivate?: (event: MouseEvent<HTMLButtonElement>) => void;
  className?: string;
};

export type AlertCloseProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  /** Accessible name for the dismiss button. Defaults to "Dismiss alert". */
  ariaLabel?: string;
};

export function AlertClose({ children, className, ariaLabel = "Dismiss alert", ...rest }: AlertCloseProps) {
  return (
    <button type="button" className={["c9y-alert-close", className].filter(Boolean).join(" ")} aria-label={ariaLabel} {...rest}>
      {children ?? <Icon name="close" size={16} />}
    </button>
  );
}

function AlertBase({ children, ariaTitle, color = "primary", dismissible = false, mounted = "visible", active, defaultActive, deactivate, className }: AlertProps) {
  const [internalActive, setInternalActive] = useState(defaultActive ?? true);
  const isActive = active ?? internalActive;
  const onDeactivate = useCallback((event: MouseEvent<HTMLButtonElement>) => {
    if (active === undefined) setInternalActive(false);
    deactivate?.(event);
  }, [active, deactivate]);

  if (dismissible && !isActive && mounted === "visible") return null;

  return (
    <div
      role="alert"
      data-color={color}
      aria-hidden={dismissible && !isActive ? "true" : undefined}
      className={["c9y-alert", `c9y-alert-${color}`, dismissible ? "c9y-alert-dismissible" : "", className].filter(Boolean).join(" ")}
    >
      <span className="sr-only">{ariaTitle || `${color} alert`}</span>
      <div className="c9y-alert-content">{children}</div>
      {/* AlertClose owns the `c9y-alert-close` class; passing it again would duplicate it. */}
      {dismissible && <AlertClose onClick={onDeactivate} />}
    </div>
  );
}

export const Alert = Object.assign(AlertBase, { Close: AlertClose });
