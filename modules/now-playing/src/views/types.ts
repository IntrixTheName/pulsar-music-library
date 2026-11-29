import type { ViewContext } from "../player";

/**
 * A Now Playing view. Built-in views and custom views (a views/<name>.js file
 * in the module's data folder exporting `mount`, and optionally `label`) use
 * the same contract.
 */
export interface ViewDef {
  id: string;
  label: string;
  /** Draw into `element`; return a cleanup function if needed. */
  mount(element: HTMLElement, ctx: ViewContext): void | (() => void);
}
