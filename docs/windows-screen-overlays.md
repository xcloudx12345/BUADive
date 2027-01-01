# Windows screen replies and annotations

## Replies

The model can emit reply_at as two integer percentages from 0 to 100 before its final answer. A done step can put the same field beside summary in its arguments. The user's requested position has priority. Without a requested position, automatic placement samples the current display for a clear area.

The current display is the display containing the user's pointer. Synthetic pointer movement is ignored. There is no eye tracking. Placement is constrained to its work area, including DPI scaling and negative desktop origins. Long answers show an ellipsis after the visible lines. The complete answer remains in history.

Cards use the bundled Inter regular font at 18 logical pixels with 27-pixel line spacing and an almost opaque light or dark backing. Tests check Vietnamese glyph coverage and at least 7-to-1 contrast against both light and dark desktop extremes. Esc dismisses the answer. The overlay lets input pass through and does not take focus.

When both on-screen answers and reply bubbles are enabled, one card is shown. Bubble-only mode retains its history stack unless the model requests a position, in which case the positioned card is used.

## Annotations

Use a current UIA id or name for exact object bounds. Set type to box, circle, arrow or label. The ellipse alias is also accepted. A simple visual target delegates grounding to installed local Dive Vision when local reflex is enabled. Its requested shape is preserved. More complex work or unsuccessful grounding returns to the main model.

Explicit coordinates are physical desktop pixels by default. After a screenshot, coordinate_space set to image uses image pixels for all primitives. A batch inherits this setting. Add scope set to screen to annotate outside the active window but inside the observed capture. Every arrow endpoint, line point and shape extent is checked. Invalid batches return an error without silently dropping individual marks.

Supported item examples follow.

~~~json
{
  "scope": "screen",
  "coordinate_space": "image",
  "items": [
    {"type":"arrow","from_x":20,"from_y":30,"to_x":100,"to_y":120},
    {"type":"circle","cx":200,"cy":120,"rx":30,"ry":20},
    {"type":"line","points":[[20,230],[100,240]]},
    {"type":"label","x":300,"y":160,"text":"Cài đặt"}
  ]
}
~~~

## Efficiency and limits

Reply positioning adds no model request. Pinned cards require no background capture. Automatic placement checks the background at most once per second after word reveal and ignores synthetic pointer activity. Fonts and rendered surfaces are cached. New text draws only newly revealed words, with a repaint when wrapping or bounds change.

Annotation surfaces have a 16,777,216-pixel budget, approximately 64 MiB per RGBA surface. Requests exceeding it return an error instead of cropping the marks. At most 256 items and 4,096 points per line are accepted. Large annotation surfaces skip stroke and fade animation to avoid repeated full-desktop uploads. Native window upload buffers can add memory beyond the raster surface.

Short Vietnamese click and highlight commands are canonicalized only for local inference. Original user text remains in turn history and is sent unchanged to the main planner. Negations and compound goals bypass local reflex. Installed Dive Vision can handle local DOM inference and simple visual annotations. Blind visual clicks continue through the main planner's existing accuracy checks.

## Verification

Windows CI runs cargo test --locked --workspace and Dive Arena replay gates. The installer workflow exports snap --tab captions and snap --tab annotations previews alongside the existing notch and model previews.

A portable harness can exercise production rasterization, layout and pure parsing on a development host. It does not prove native Windows input pass-through, focus handling, live model latency or behavior on a physical multi-monitor setup. Those need Windows runtime testing.
