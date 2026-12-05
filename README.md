# patui

Windows and widgets for pat programs, outside a browser: egui drawn with
wgpu in a winit window, on macOS, Linux and Windows.

```pat
from patui.app import open_window, UiError

def main() throws UiError:
    """A counter."""
    var app = open_window("Counter", 400, 200)
    var n = 0
    while app.frame():
        app.heading(f"{n} clicks")
        if app.button("Click"):
            n += 1
```

![the demo](docs/demo.png)

## Use it

In your project's `pat.toml` (pat 0.7.4 or later):

```toml
[dependencies]
patui = { github = "pat-language/patui", tag = "v0.1.0" }
```

pat fetches it on the next build and records the commit in `pat.lock`.

## How it works

The program owns the loop. `frame()` draws the frame built so far, reads
the window's events (waiting a little when nothing happens, so a still
window costs no CPU) and begins the next frame; it returns `false` once
the window is closed. A widget draws and answers at once (egui's
immediate mode): `button` returns whether it was clicked this frame,
`slider_int` the value after the user moved it. The program's state is
its own variables: no callbacks, nothing captured.

A container returns a guard: bound by `with`, the block's widgets go
inside it, and the guard's drop closes it.

```pat
with w = app.window("Parameters"):
    k = app.slider_int("k", k, 11, 31)
    with r = app.row():
        if app.button("Run"):
            run(k)
        if app.button("Stop"):
            stop()
with p = app.plot("loss", 200.0):
    p.line("train", steps, train_loss)
    p.line("test", steps, test_loss)
```

## The interface (`patui.app`)

| | |
|---|---|
| `open_window(title, w, h) -> App throws UiError` | a window |
| `headless(w, h) -> App` | an app without a window (tests) |
| `app.frame() -> bool` | draw, read events, begin the next frame |
| `window(title, x, y)`, `row()`, `column()`, `indent()` | containers (guards) |
| `label`, `heading`, `mono`, `separator`, `space` | text and layout |
| `button(text) -> bool` | clicked this frame |
| `checkbox(text, v) -> bool` | |
| `slider_int(text, v, lo, hi)`, `slider(text, v, lo, hi)`, `drag(text, v, speed)` | numbers |
| `text(label, v) -> str`, `text_area(label, v) -> str` | text fields |
| `combo(text, options, i) -> int` | a drop-down list |
| `progress(fraction, text)` | a progress bar |
| `table(id, header, rows, max_height)` | a striped table, scrolling |
| `plot(id, height)` → `p.line(name, xs, ys)`, `p.points(...)` | a plot (zoom and pan with the mouse) |
| `texture(name, rgba, w, h) -> int`, `image(tex, scale)` | images |
| `request_repaint()` | the next frame without waiting (animation, progress) |
| `screenshot(path) -> bool` | the next frame drawn, written as a PNG |
| `click(label)`, `type_text(label, text)` | headless: input for the next frames |

## Layout of the repository

- `src/app.pat`: the package (its `extern "C"` block is the native
  library's interface).
- `native/`: the native library, a Rust crate (egui 0.37, egui-wgpu,
  egui-winit, egui_plot, winit 0.30 with `pump_app_events`).
  `pat.toml`'s `[native]` section names it: pat builds it with cargo,
  links its static library into compiled programs (with the macOS
  frameworks it lists) and loads its shared library in `pat run` and
  `pat test`.
- `examples/demo.pat`: every widget, a live plot, a table.
  `cd examples && pat run demo.pat` (or `patc demo.pat -o demo.bin`);
  `pat run demo.pat --shot demo.png` writes a screenshot after 30 frames
  and exits.
- `tests/`: headless tests (`cd tests && pat test`): clicks, typing,
  every container and widget.

## Limits (v1)

- One window per app; a window inside the app is moved by its title bar
  and sized by its content (no resizing, no collapsing).
- A window needs the main thread (macOS's rule): open it from `main`,
  not from a spawned task. The notebook kernel cannot open one.
- Text in tables and drop-down lists cannot contain tabs or newlines
  (they are replaced by spaces).
- A compiled program carries the native library (about 14 MB).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or
  <http://opensource.org/licenses/MIT>)

at your option.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
