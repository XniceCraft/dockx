# Dock design guidelines

The visual base is **shadcn/ui** semantic tokens on the **Tailwind** scale, with a WhiteSur-style glass surface. These are design values to apply in GPUI; the app does not use CSS or Tailwind itself.

## 1. Principles

1. **Quiet surface, colorful apps.** The dock is neutral. Color comes from the icons and their tiles.
2. **Smooth over fancy.** Clean corners matter more than blur.
3. **Use tokens.** No one-off colors, sizes or durations in components.
4. **Never steal attention.** No looping or bouncing animation.

## 2. Color

Neutrals use Tailwind **zinc**. Follow the Windows app theme.

| Token | Light | Dark | Use |
|---|---|---|---|
| `background` | `#ffffff` at 72% | `#18181b` at 72% | Dock surface |
| `foreground` | `#09090b` | `#fafafa` | Text |
| `popover` | `#ffffff` | `#18181b` | Tooltip, menu |
| `popover-foreground` | `#09090b` | `#fafafa` | Tooltip and menu text |
| `muted` | `#f4f4f5` | `#27272a` | Neutral tile |
| `muted-foreground` | `#71717a` | `#a1a1aa` | Hints |
| `accent` | `#f4f4f5` | `#27272a` | Menu item hover |
| `border` | `#000000` at 10% | `#ffffff` at 12% | Outlines |
| `ring` | `#3b82f6` | `#60a5fa` | Drop target |
| `indicator` | `#3f3f46` | `#e4e4e7` | Running dot |
| `destructive` | `#dc2626` | `#f87171` | Remove |

If Windows transparency effects are off, set `background` to 100%.

### Tile tint

Based on the icon's main color:

| State | Light | Dark |
|---|---|---|
| Rest | 20% | 28% |
| Hover | 30% | 38% |
| Pressed | 38% | 46% |

The tint stays translucent so an icon of the same hue remains visible.

## 3. Spacing and size

Base unit is 4 px, as in Tailwind. All values are logical pixels and scale with Windows DPI.

| Element | Value | Tailwind |
|---|---|---|
| Dock width | 64 | `w-16` |
| Dock padding | 8 | `p-2` |
| Tile | 48 × 48 | `size-12` |
| Icon | 32 × 32 | `size-8` |
| Gap between tiles | 8 | `gap-2` |
| Distance from screen edge | 12 | `left-3` |
| Running dot | 4 × 4 | `size-1` |

Dock height for *n* apps: `n × 48 + (n − 1) × 8 + 16`.

If the height would pass 80% of the screen, the list scrolls.

## 4. Shape

| Element | Radius | Tailwind |
|---|---|---|
| Dock | 24 | `rounded-3xl` |
| Tile | 16 | `rounded-2xl` |
| Menu | 8 | `rounded-lg` |
| Menu item | 4 | `rounded-sm` |
| Tooltip | 6 | `rounded-md` |
| Running dot | Full | `rounded-full` |

Keep corners concentric: dock radius (24) = tile radius (16) + padding (8).

## 5. Depth

| Element | Border | Shadow |
|---|---|---|
| Dock | 1 px `border` | `shadow-lg` |
| Tooltip | 1 px `border` | `shadow-md` |
| Menu | 1 px `border` | `shadow-md` |
| Tile | None | None |

- `shadow-md`: `0 4 6 -1` and `0 2 4 -2`, black at 10%
- `shadow-lg`: `0 10 15 -3` and `0 4 6 -4`, black at 10%

The window needs transparent space around the pill for the shadow. That space must not block clicks.

For a glass highlight, add a 1 px inner line along the top: white at 40% (light) or 8% (dark).

## 6. Typography

Font: **Geist**, the Windows system font.

| Use | Size / line | Weight | Tailwind |
|---|---|---|---|
| Tooltip | 12 / 16 | 500 | `text-xs font-medium` |
| Menu item | 14 / 20 | 400 | `text-sm` |

## 7. Motion

| Action | Duration | Change |
|---|---|---|
| Tile hover | 150 ms | Scale to 1.08 |
| Tile press | 100 ms | Scale to 0.96 |
| Tooltip | 150 ms, after 400 ms delay | Fade, move 4 px right |
| Dock hide and show | 200 ms | Fade, slide left |
| Reorder | 200 ms | Tiles move to new place |

Easing is Tailwind `ease-out`: `cubic-bezier(0, 0, 0.2, 1)`.

If Windows animations are turned off, change states instantly.

## 8. Components

### App tile
| State | Appearance |
|---|---|
| Rest | Tint, icon centered |
| Hover | Stronger tint, scale 1.08, tooltip |
| Pressed | Strongest tint, scale 0.96 |
| Running | Dot at the left of the tile, centered in the dock padding |
| Focused | Dot stretches to 4 × 16 |
| Missing target | Neutral tile, icon at 40% |
| Dragging | 80% opacity, `shadow-md` |

### Tooltip
App name, to the right of the dock with an 8 px gap. Padding 6 × 12.

### Context menu
Minimum width 160, padding 4. Items are 32 high with 8 px side padding. Order: Open, Open file location, separator, Remove.

### Drop target
While dragging a file over the dock, show a 2 px `ring` outline and a line at the insert position. Unsupported files show the "not allowed" cursor.

### Empty dock
One dashed tile with a plus sign. Tooltip: "Drop an app here".

## 9. Accessibility

- Text contrast of at least 4.5:1.
- State is never shown by color alone: the dot changes shape when focused.
- Every tile has the app name as its accessible label.
- Click targets are 48 × 48.

## 10. Do and don't

| Do | Don't |
|---|---|
| Keep the dock neutral | Tint the whole dock from an icon |
| Keep original icon art | Recolor or crop icons |
| Use the 4 px scale | Add in-between values |
| Test on light and dark wallpapers | Judge contrast on one wallpaper |
