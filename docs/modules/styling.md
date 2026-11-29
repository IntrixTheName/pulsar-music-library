# Module styling

Modules draw plain DOM inside Pulsar's window. To look like the rest of Pulsar and follow the theme and accent color, use the **module kit**: a small set of `pulsar-*` classes and Pulsar's theme variables. Unlike Pulsar's internal class names (which may change in any release), these are part of the module API and keep their names.

Your own classes should carry a prefix (`np-…`, `lh-…`) so they never clash with Pulsar's. The `hidden` attribute always hides an element with a `pulsar-*` class, whatever its display type.

## Theme variables

| Variable | Use |
|---|---|
| `--bg-app`, `--bg-panel`, `--bg-panel-alt` | Backgrounds: the window, sidebars, the main panel |
| `--bg-elevated`, `--bg-input`, `--bg-hover` | Raised surfaces, text boxes, hovered rows |
| `--bg-selected` | Selected rows |
| `--border`, `--border-strong` | Lines and outlines |
| `--text`, `--text-muted`, `--text-faint` | Text, secondary text, hints |
| `--accent`, `--accent-hover`, `--accent-soft`, `--accent-text`, `--text-on-accent` | The accent color (Settings › Personalization): solid, hovered, a light tint, as text on panels, text on an accent background |
| `--playing` | The playing track's text color |
| `--danger`, `--danger-soft` | Errors and destructive actions |
| `--space-1` … `--space-7` | Spacing: 2, 4, 6, 8, 12, 16, 24 px |
| `--radius-sm`, `--radius-md`, `--radius-lg` | Corner radii |
| `--font-ui`, `--font-mono`, `--font-size-xs` … `--font-size-xl` | Fonts and sizes (11–18 px) |
| `--toolbar-height`, `--header-height` | 36 px toolbars, 24 px table headers |

## Classes

| Class | What it is |
|---|---|
| `pulsar-panel` | A full-height column: toolbars on top, `pulsar-scroll` below. Add `pulsar-panel--sidebar` for the sidebar background. |
| `pulsar-toolbar` | A 36 px bar with a bottom line, like the Library's header. A `pulsar-spacer` inside pushes what follows to the right. |
| `pulsar-scroll` | Fills the remaining height and scrolls. |
| `pulsar-section-header` | Small upper-case heading in a list. |
| `pulsar-empty` | A centered, faint message ("Nothing found"). |
| `pulsar-muted`, `pulsar-faint`, `pulsar-error` | Secondary text, hint text, error text. |
| `pulsar-badge` (`--accent`, `--danger`) | A small rounded count or label. |
| `pulsar-button` (`--primary`, `--danger`, `--small`) | Buttons, like Pulsar's. |
| `pulsar-icon-button` | A square, borderless button holding an SVG icon. |
| `pulsar-input`, `pulsar-select`, `pulsar-textarea` | Text box, drop-down, multi-line text. |
| `pulsar-checkbox` | A `<label>` holding an `<input type="checkbox">` and its text. |
| `pulsar-segmented` | A row of exclusive buttons; mark the chosen one `is-active`. |
| `pulsar-tabs` | Tabs like the right sidebar's; mark the chosen `<button>` `is-active`. |
| `pulsar-list` | A `<ul>`/`<ol>` of rows with hover; rows can be `is-selected`, `is-playing` or `is-dimmed`. |
| `pulsar-table` | A dense table with a sticky header; rows can be `is-selected`, `is-playing` or `is-dimmed`, cells `is-number` (right-aligned digits). |

```js
element.innerHTML = `
  <div class="pulsar-panel">
    <div class="pulsar-toolbar">My tool <span class="pulsar-spacer"></span>
      <button class="pulsar-button pulsar-button--primary">Run</button></div>
    <div class="pulsar-scroll"><ul class="pulsar-list"><li class="is-selected">First</li></ul></div>
  </div>`;
```

That markup is fixed text. Set tags, lyrics, file names and anything else that comes from a file with `textContent` afterwards, never as part of the `innerHTML` string.

The official modules (`modules/` in the repository) use these classes throughout and are good examples.
