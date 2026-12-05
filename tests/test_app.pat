"""patui.app headless: frames, widgets answering clicks and typing, the
containers' guards."""

from patui.app import headless

def test_button_click():
    """A click queued on a button shows on the next frame, once."""
    var app = headless(400, 300)
    var clicks = 0
    for f in range(4):
        assert app.frame()
        app.heading("Test")
        if app.button("Run"):
            clicks += 1
        if f == 0:
            assert app.click("Run")
    assert clicks == 1
    assert app.frames() == 4
    assert not app.click("Missing")

def test_checkbox_and_text():
    """A checkbox flips on a click; a text field takes typed text (its
    click first, the text on the frame after)."""
    var app = headless(400, 300)
    var on = false
    var name = "ab"
    for f in range(5):
        assert app.frame()
        on = app.checkbox("Verbose", on)
        name = app.text("Name", name)
        if f == 0:
            assert app.click("Verbose")
        if f == 1:
            assert app.type_text("Name", "c")
    assert on
    assert name == "abc" or name == "cab"

def test_containers_and_widgets():
    """Windows, rows, columns, a plot, a table, a combo, sliders, an image:
    a frame with all of them, twice, and a click inside a window."""
    var app = headless(800, 600)
    var k = 21
    var x = 0.5
    var pick = 1
    var hits = 0
    var tex = app.texture("dot", [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255], 2, 2)
    assert tex > 0
    for f in range(3):
        assert app.frame()
        with w = app.window("Parameters"):
            k = app.slider_int("k", k, 11, 31)
            x = app.slider("x", x, 0.0, 1.0)
            with r = app.row():
                app.label("left")
                if app.button("Go"):
                    hits += 1
            pick = app.combo("mode", ["fast", "slow"], pick)
        with c = app.column():
            app.mono("mono")
            app.separator()
            app.progress(0.25, "a quarter")
            with i = app.indent():
                app.label("indented")
        with p = app.plot("curve", 150.0):
            p.line("y = x^2", [0.0, 1.0, 2.0], [0.0, 1.0, 4.0])
            p.points("data", [0.5, 1.5], [0.3, 2.1])
        app.table("t", ["name", "n"], [["a", "1"], ["b", "2"]], 100.0)
        app.image(tex, 4.0)
        if f == 0:
            assert app.click("Go")
    assert hits == 1
    assert k == 21 and pick == 1
