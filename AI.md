---
name: pyroquad
description: Cross-platform Python game engine based on Macroquad (2D, 3D, Rapier3D physics, shaders, WASM/Pyodide).
---

# pyroquad Skill

## Overview & Requirements
- **Platforms:** Windows, macOS, Linux, and **WebAssembly / Browser** via Pyodide (`micropip.install("pyroquad")`, Chrome 137+ with JSPI).
- **Python:** >= 3.9 (3.14 recommended). Strict typing without `Any`; use **Pylance (Standard)** for IDE discovery.
- **Architecture:** No subclassing of engine types; no `async`/`await` functions (even in WASM, synchronous `while True: ... next_frame()` works via JSPI).
- **Dynamic Attributes Trap:** 2D/3D engine objects allow arbitrary Python attributes (`__dict__`) so you can attach game state (e.g. `enemy.hp = 100`), **but typos like `cube.position = ...`, `cube.rotation = ...`, or `mesh.color = ...` silently write to `__dict__` and do NOT error or affect rendering!**

---

## Lifecycle, Config & Main Loop

### Startup & `Config`
Call `activate_engine(config)` **once per process** before any engine calls. Calling blocking functions before `activate_engine()` raises `RuntimeError`.

```python
from pyroquad import *

activate_engine(Config(
    window_title="My Game",
    window_width=1280,
    window_height=720,
    high_dpi=True,                      # default True — see DPI note below!
    fullscreen=False,                   # if True, monitor size overrides width/height
    window_resizable=True,
    swap_interval=None,                 # None = V-Sync, 0 = uncapped
    sample_count=1,
    stop_python_when_closing_window=True,
))
```

- **High-DPI Default (`high_dpi=True`):** `screen_width()` and `screen_height()` return **logical** coordinates (`window_size / screen_dpi_scale()`), NOT `window_width`/`window_height` (e.g. `1280x720` at 175% Windows scaling yields `731x411`). Never hardcode pixel layouts against `window_width`/`window_height`—use `screen_width()`/`screen_height()`, a virtual `Camera2D`, or `high_dpi=False`.
- **Thread Safety:** Fully thread-safe. On **macOS**, call `activate_engine()` on the main thread; there, the engine shares the main thread, so blocking calls from worker threads (e.g. `Texture2D(...)`, `measure_text()`, `get_screen_data()`, `is_quit_requested()`) wait until the main thread next calls the engine (at latest `next_frame()`). On macOS, never `join()` such a worker on the main thread without pumping `next_frame()`. (On Windows/Linux the engine runs on its own OS thread; `screen_width()`/`screen_height()` are lock-free atomics everywhere.)

### What `next_frame(physics_step: float | None = 0.0)` Does (In Order)
1. Executes all registered `tick(obj)` callbacks (calling `next_frame()` inside a `tick()` raises `RuntimeError`).
2. Flushes draw calls, presents the frame, and updates input state & `get_delta_time()`.
3. **Resets the active camera** to the default 2D camera and **resets the active `Material`** to default.
4. Steps Rapier3D physics/collisions:
   - `None`: skip Rapier completely.
   - `0.0` *(default)*: update collisions only, no dynamic motion.
   - `float > 0`: step physics and collisions — clamp dt to prevent tunneling: `next_frame(min(get_delta_time(), 1.0 / 30.0))`.
   - Use `step_physics(dt)` for additional manual sub-steps if needed.
5. Clears the screen buffer to `Color.BLACK`.

### Minimal Loops
```python
# Automatic quit on window close
from pyroquad import *
activate_engine()
while True:
    # update & draw
    next_frame()
    examples.limit_fps(60)  # omit on WASM when V-Sync is on
```

```python
# Intercept window close for cleanup
from pyroquad import *
activate_engine()
prevent_quit()
while not is_quit_requested():
    # update & draw
    next_frame()
    examples.limit_fps(60)
# run cleanup here
```
`is_quit_requested()` only works when `prevent_quit()` has been called. (`stop_python_when_closing_window=False` only stops the OS window close from calling `process::exit(0)` when `prevent_quit()` is not active.)

---

## Coordinates, Pivots, Angle Units & Colors

- **2D Coordinates:** `(0, 0)` is **top-left**, `+X` right, `+Y` down.
- **3D Coordinates:** Right-handed, **`+Y` up** (default gravity `(0, -9.81, 0)`).
- **Origin / Pivot Rules:**
  - **Top-left:** `draw_rectangle`, `draw_rectangle_lines`, `draw_texture`.
  - **Center:** `Rectangle`, `Circle`, `draw_circle`, `draw_poly`, `draw_arc`, `draw_hexagon`, `draw_ellipse` *(note: `draw_ellipse` `w, h` are semi-axes/radii, not diameters)*.
  - **Left-baseline:** `draw_text` and `draw_multiline_text` *(for both, `y` is the first line's baseline; top of line 1 is `y - measure_text(first_line, ...).offset_y`)*.
- **Angle Units (Degrees vs Radians):**
  - **Radians:** `Rectangle.rotation`, `Circle.rotation`, all 3D `.rot` & `.rotate_around()` (Euler XYZ), `Camera3D.fovy`, `draw_text` / `draw_multiline_text` / `get_text_center` `rotation`, `draw_cube_wires`, `Quat.*`, `Mat4.from_rotation_*`, `Vec*.angle_between`, `polar_to_cartesian`.
  - **Degrees:** `Camera2D.rotation`, `draw_poly`, `draw_poly_lines`, `draw_arc`, `draw_ellipse`, `draw_ellipse_lines`, `Material.COLOR_GRADING` `hue_shift`.
- **Colors:** `Color(r=1.0, g=1.0, b=1.0, a=1.0)` uses floats `0.0..1.0` (no `from_rgba` helper). Pre-defined colors are `UPPER_SNAKE_CASE` class attributes (`Color.RED`, `Color.WHITE`, `Color.DARK_BLUE`, `Color.INVISIBLE`, etc.).
  - **CRITICAL:** Pre-defined `Color.*` attributes are **shared mutable singletons**! Doing `c = Color.RED; c.a = 0.5` permanently mutates `Color.RED` globally. Always create a new `Color(r, g, b, a)` when modifying channels.

---

## Math (`glam` Types)
- Types: `Vec2`, `Vec3`, `Vec4`, `BVec2`, `BVec3`, `BVec4`, `Quat`, `Mat4`, `EulerRot`.
- **Immutable vectors:** You cannot mutate `.x`/`.y`/`.z` in place; reassign instead (`v += Vec2(1, 0)`, `obj.pos += Vec3(0, 1, 0)`). Scalar arithmetic broadcasts (`Vec2(1, 0) + 1 == Vec2(2, 1)`).
- **Constants are properties (NOT callable):** `Vec2.ZERO`, `Vec3.ZERO`, `Vec3.ONE`, `Vec3.X/Y/Z`, `Quat.IDENTITY`, `Mat4.IDENTITY` *(never `Vec3.ZERO()`)*.
- **Static constructors:** `Vec2.splat(v)`, `Vec3.splat(v)`, `Quat.from_euler(EulerRot.XYZ, x, y, z)`, `Quat.from_axis_angle(axis, rad)`, `Mat4.from_translation(v)`, `Mat4.from_rotation_translation(quat, pos)`. Convert back with `quat.to_euler(EulerRot.XYZ)` and `mat.transform_point3(v)`.
- **Common vector methods:** `.normalize()`, `.normalize_or_zero()`, `.length()`, `.length_squared()`, `.dot(rhs)`, `.cross(rhs)` (`Vec3`), `.distance(rhs)`, `.angle_between(rhs)`, `.project_onto(rhs)`, `.clamp_length(min, max)`, `.move_towards(rhs, d)`.

---

## 2D Objects, Drawing & Text

### 2D Objects (`Rectangle`, `Circle`)
- **`Rectangle`**:
  - `Rectangle(position=Vec2(100, 100), rotation=0.0, scale=Vec2(100, 100), color=Color.WHITE, texture=None)` (`position` = center, `scale` = full width/height).
  - `Rectangle.from_xy(x1=0.0, y1=0.0, x2=100.0, y2=100.0, color=Color.WHITE, texture=None)` and corner properties `x1, y1, x2, y2`.
- **`Circle`**:
  - `Circle(position=Vec2(100, 100), rotation=0.0, radius=50.0, color=Color.WHITE, texture=None)` — has **NO `.scale`** and **`sides` is NOT a constructor kwarg** (set it after construction via `circle.sides = 16`, default `20`).
- **2D Properties:** `.position`, `.rotation` (radians), `.scale` (`Rectangle` only), `.color`, `.texture`.
- **Drawing:** `draw_all_objects()` **ONLY draws 3D objects**! Draw 2D objects with `obj.draw()` or `batch_draw_shapes(seq_of_rect_or_circle)` (use `batch_draw_shapes` for large counts — much faster than Python loops).
- **2D Collisions:** `a.collides_with(b) -> bool` and fast native `a.collides_with_list(objs) -> list[Rectangle | Circle]` (returns the colliding objects directly; much faster than Python loops).
- **`tick()` Callbacks & Leak Warning:**
  - `obj.tick(fn)` requires `def fn(obj): ...` accepting the owning object as its single argument.
  - Stops automatically when `obj` is garbage-collected.
  - **CRITICAL:** The engine holds a **strong reference** to `fn`. Never capture `obj` inside `fn`'s closure (directly or inside a dict/list captured by `fn`) or `obj` will leak forever—always operate on the `obj` parameter passed to `fn(obj)`.

### Immediate 2D Drawing & Textures
- `clear_background(color)`, `draw_rectangle(x, y, w, h, color)`, `draw_rectangle_lines(x, y, w, h, thickness, color)`, `draw_circle(x, y, r, color)`, `draw_line(x1, y1, x2, y2, thickness, color)`, `draw_texture(tex, x=0.0, y=0.0, color=Color.WHITE)`.
- **No `draw_texture_ex` or `Rect`:** `draw_texture` always draws at native pixel size with top-left `(x, y)`. To scale, rotate, or tint a texture into a target box, use `Rectangle(..., texture=tex)` or `Rectangle.from_xy(..., texture=tex)` (and `Color.WHITE` for no tint). To crop a sub-region, use `img.slice(x1, y1, x2, y2).to_texture()`.

### Text (CRITICAL Parameter-Order Trap!)
`draw_text` and `draw_multiline_text` **swap `color` and `font_size`** (and `draw_text` differs from Macroquad):
```python
# draw_text: color BEFORE font_size (x, y required)
draw_text(text, x, y, color=Color.WHITE, font_size=20, font=None, font_scale=1.0, font_scale_aspect=1.0, rotation=0.0) -> TextDimensions

# draw_multiline_text: font_size BEFORE color (x, y required)
draw_multiline_text(text, x, y, font_size=20, color=Color.WHITE, font=None, rotation=0.0, line_distance_factor=None, font_scale=1.0, font_scale_aspect=1.0) -> None
```
**Always pass `color=` and `font_size=` as keyword arguments!**
- Measure layout: `dims = measure_text(text, font=None, font_size=20, font_scale=1.0)` → `dims.width`, `dims.height`, `dims.offset_y` (or `get_text_center(...)`). Note: `measure_text()` does **not** split on `\n` (measure multiline strings line-by-line via `text.splitlines()`). Both `draw_text` and `draw_multiline_text` treat `y` as the first line's baseline.

---

## 3D Objects, Physics & Colliders

### Constructing & Mutating 3D Objects
- **Primitives:** `Cube`, `Sphere`, `Cylinder`, `Pill` all share:
  ```python
  Cube(position=Vec3.ZERO, rotation=Vec3.ZERO, scale=Vec3.ONE,
       color=Color.WHITE, texture=None, collider_type=Collider.NONE())
  ```
  *(Also `Cube.from_xyz(x1, y1, z1, x2, y2, z2, ...)`.)*
- **Meshes (`.glb`, `.gltf`, `.obj`):** `Mesh` has **NO** `(vertices, indices)` constructor. Load via:
  ```python
  mesh = Mesh.from_file_data(load_file("model.glb"), texture=None, collider_type=Collider.NONE())
  ```
  For procedural 3D meshes, build ASCII `.obj` bytes (with `vn` normals, and optional `v x y z r g b` vertex colors or a `Texture2D`) and pass `FileData.from_raw_bytes(obj_bytes)`.
- **CRITICAL Constructor vs Property Asymmetry:**
  - Constructors accept `position=`, `rotation=`, `scale=`, `color=`, `texture=`, `collider_type=`.
  - Instance properties are **`.pos`**, **`.rot`** (`Vec3` Euler XYZ **radians**), **`.scale`**, **`.physics`**.
  - There are **NO** `.position`, `.rotation`, `.color`, or `.texture` properties after construction! Assigning `cube.rotation = ...` silently writes to `__dict__` and does nothing!
- **Scale = Full Extent / Diameter:**
  - `Cube`: half-extents = `scale / 2`.
  - `Sphere`: **diameter = `scale.x`**, so **radius = `scale.x / 2`** (Rapier ball uses `scale.x / 2`).
  - `Cylinder`: radius = `scale.x / 2`, height = `scale.y`.
  - `Pill` quirk: visual total height = `scale.y`, while Rapier capsule height = `scale.y + scale.x`.

### Drawing & Object Lifetime
- 3D objects default to `draw_each_frame=True` and are depth-buffered; call `draw_all_objects()` under an active `Camera3D` to render them (order doesn't matter). Default 3D shader has **no alpha blending** (`color.a < 1.0` still draws a **solid opaque** mesh; call `obj.set_draw_each_frame(False)` to hide trigger/sensor volumes, or use a custom `Material` with `color_blend` for 3D transparency).
- **Lifetime = Reference Count:** Unreferenced 3D objects (`Cube(...)` not stored in a variable/list) are immediately dropped and vanish. Store live objects in a list; deleting all Python references stops rendering, `tick()`, and physics. (Avoid holding extra refs in dicts/closures; use `weakref.WeakKeyDictionary` if mapping objects.)
- Immediate 3D helpers: `draw_grid(slices, spacing, axes_color, other_color)`, `draw_line_3d(start, end, color)`, `draw_cube(...)`, `draw_cube_wires(...)`, `draw_plane(...)`, `draw_skybox(tex)` *(must be drawn **first** after `cam3d.set_camera()`; panics under a 2D camera)*.

### Rapier3D Physics & Colliders
- **Collider types:** `Collider.NONE()`, `Collider.SENSOR()` (kinematic trigger detecting `DYNAMIC`/`FIXED`/`SENSOR`), `Collider.FIXED(friction=0.5, restitution=0.0, is_sensor=False, detect_kinematic=True)`, `Collider.DYNAMIC(gravity_scale=1.0, friction=0.5, restitution=0.7, density=1.0)`. *(NOT `ColliderOptions`!)*
- **CRITICAL:** Always pass `collider_type=Collider.DYNAMIC(...)` **in the constructor**. Calling `obj.set_collider(Collider.DYNAMIC())` on an existing non-dynamic object does NOT populate `obj.physics` and leaves `.pos` returning stale cached coordinates.
- **`obj.physics` (`Physics | None`, only on `DYNAMIC`):**
  - `set_linear_velocity(Vec3)`, `get_linear_velocity()`, `set_angular_velocity(Vec3)`, `get_angular_velocity()`, `apply_impulse(Vec3)`, `add_force(Vec3)` *(not `apply_force`)*, `add_torque(Vec3)`, `add_torque_impulse(Vec3)`, `set_density(float)`, `get_mass()`, `set_friction(float)`, `set_gravity_scale(float)`, `set_linear_damping(float)`, `set_angular_damping(float)`, `enable_ccd(bool)`.
  - **Quirks:** Pass `set_restitution(0.6)` **positionally** (kwarg is misspelled `restitiution`); axis lock methods have capital `A`: `lock_rotation_x_Axes(bool)`, `lock_rotation_y_Axes(bool)`, `lock_rotation_z_Axes(bool)`. Never call methods on a saved `Physics` handle after its owning object is GC'd (raises `Exception`).
- **Collision queries:** `obj.check_collision() -> list[Cube | Cylinder | Mesh | Pill | Sphere]` returns live references to currently intersecting/contacting 3D objects (compare via `==`). Prefer `if hits := obj.check_collision():` over `does_collide()` (which checks pair existence without filtering for active contact). Two `FIXED` bodies never report collisions with each other, **but `Collider.SENSOR()` detects overlapping `FIXED` floors/walls**—lift sensors slightly off static surfaces or filter `check_collision()` (e.g. `[o for o in sensor.check_collision() if o != floor]`).

---

## Cameras, Mixed 3D+2D & Render Targets

Cameras reset to the default 2D screen camera after `next_frame()`. Set the camera every frame before drawing.

### `Camera2D`
- Default `Camera2D()` maps NDC `[-1, 1]` (NOT pixels).
- **Fixed virtual resolution `W x H` (top-left `(0,0)`, Y-down):**
  ```python
  cam2d = Camera2D(target=Vec2(W / 2, H / 2), zoom=Vec2(2.0 / W, 2.0 / H))
  ```
- **Follow camera (1:1 logical pixels scaled by `zoom_factor`):**
  ```python
  cam2d = Camera2D(
      target=player_pos,
      zoom=Vec2(2.0 / screen_width() * zoom_factor, 2.0 / screen_height() * zoom_factor),
  )
  ```
- **CRITICAL `from_display_rect` Trap:** `Camera2D.from_display_rect(x1, y1, x2, y2)` takes **two corners** (not `x, y, w, h`) AND produces **negative `zoom.y`** (renders **UPSIDE DOWN** on screen!). If using it for screen rendering, immediately flip: `cam.zoom = Vec2(cam.zoom.x, -cam.zoom.y)`.
- World↔Screen conversion: `world = cam2d.screen_to_world(get_mouse_position())`, `screen = cam2d.world_to_screen(world)`.
- Sub-viewports / PIP: pass `viewport=(x, y, w, h)` to `Camera2D`/`Camera3D`, or bracket temporary cameras with `push_camera_state()` / `pop_camera_state()`.

### `Camera3D` & Mixed 3D + 2D Scenes
```python
cam3d = Camera3D(
    position=Vec3(0, 5, 10),   # NEVER omit! Default (0,-10,0) is collinear with up=(0,1,0)
    target=Vec3.ZERO,
    up=Vec3(0, 1, 0),
    fovy=math.radians(45.0),   # radians!
    projection=Projection.Perspective,  # orthographic is Projection.Orthographics (plural!)
)
```
- **Built-in FPS/Fly Camera:** `player = examples.PlayerCamera(position=Vec3(0, 2, 5), target=Vec3.ZERO)` → call `player.update()` each frame (handles WASD + mouse look + `set_camera()`).
- **Mixed 3D + 2D Draw Order:** Always draw 3D **first**, then switch to 2D for HUD/UI:
  ```python
  cam3d.set_camera()
  draw_all_objects()
  set_default_camera()   # restores default screen-space 2D camera
  draw_text("HUD", 16, 28, color=Color.WHITE, font_size=24)
  ```

### `RenderTarget` & Screenshots (`get_screen_data`)
- Create once and reuse across frames: `rt = render_target(w, h, RenderTargetParams(sample_count=1, depth=True))` (`depth=True` is **mandatory** for 3D render targets; match `Camera3D.aspect` to the destination quad aspect to avoid stretching).
- Attach via `Camera3D(..., render_target=rt)` or `Camera2D(..., render_target=rt)`. Read via `rt.texture`.
- **CRITICAL OpenGL Y-Flip:** `rt.texture` is **upside down** when drawn to screen via `Rectangle` or `draw_texture`! Flip V in your fragment shader (`vec2(uv.x, 1.0 - uv.y)`) or flip the destination quad (`Rectangle(position=..., scale=Vec2(sw, -sh), texture=rt.texture)`).
- **`get_screen_data() -> Image`:** Must be called **BEFORE** `next_frame()` (after `next_frame()` the buffer is cleared to black). Returns **physical** pixel dimensions with **bottom-up** rows—call `img.flip_vertical()` before top-down inspection or saving.

---

## Custom Shaders & `Material`
There is **no** `load_material()`, `MaterialParams`, `gl_use_material()`, or `mat.stop_using()`.

### Built-in Post-Processing (`Material.COLOR_GRADING`)
```python
grade = Material.COLOR_GRADING
grade.set_uniform("saturation", UniformType.Float1([0.3]))
grade.start_using()
draw_rectangle()        # no args or 2D cam needed: vertex shader stretches texcoord fullscreen
use_default_material()  # UI drawn after stays ungraded
```
- Uniforms (all start neutral): `Float1`: `exposure` (`0.0`), `temperature` (`0.0`, `-1..1`), `tint` (`0.0`, `-1..1`), `contrast` (`1.0`), `brightness` (`0.0`), `hue_shift` (`0.0`, degrees), `saturation` (`1.0`), `intensity` (`1.0`); `Float3`: `lift` (`[0,0,0]`), `gamma` (`[1,1,1]`), `gain` (`[1,1,1]`).

### Custom `Material` (GLSL ES 1.00)
```python
mat = Material(
    vertex_shader=Material.DEFAULT_VERTEX_SHADER,
    fragment_shader=FRAG_SRC,
    name="post_fx",
    uniform_descriptions=[UniformDesc.Float1("time"), UniformDesc.Float4("tint")],
    pipeline_params=PipelineParams(
        # 3D requires: depth_test=Comparison.LessOrEqual, depth_write=True
        color_blend=BlendState(
            Equation.Add,
            BlendFactor.Value(BlendValue.SourceAlpha),
            BlendFactor.OneMinusValue(BlendValue.SourceAlpha),
        ),
    ),
)
mat.set_uniform("time", UniformType.Float1([elapsed]))         # wrap in list!
mat.set_uniform("tint", UniformType.Float4([1, 0.9, 0.8, 1]))
mat.start_using()
# ... draw ...
use_default_material()
```
- Vertex attributes: `position` (`vec3`), `texcoord` (`vec2`), `color0` (`vec4` in **0..255** — divide by `255.0`), optional `normal` (`vec4`).
- `Material.DEFAULT_VERTEX_SHADER` outputs **`varying lowp vec2 uv; varying lowp vec4 color;`** (with `color = color0 / 255.0` already normalized); custom fragment shaders paired with it should declare those exact varyings.
- **Built-in uniforms & samplers (do NOT declare in `uniform_descriptions` or `textures`):** `Projection`, `Model`, `_Time`, `Texture`, `_ScreenTexture` (auto-copies everything drawn so far).
- **`UniformType` values MUST be wrapped in a list** (`UniformType.Float1([x])`, `UniformType.Int1([i])`, etc.), except `UniformType.Mat4(mat4)`.
- Default `PipelineParams()` disables both depth testing and alpha blending. Note `BlendFactor.Zero()` and `BlendFactor.One()` must be called with `()`.

---

## Input, Assets, Futures & Audio

### Input (Set-Based — NO `is_key_down()` / `is_mouse_button_pressed()`)
- **Keyboard:** `get_keys_down()`, `get_keys_pressed()`, `get_keys_released()` → `set[KeyCode]` (PascalCase: `KeyCode.W`, `KeyCode.Space`, `KeyCode.Escape`, `KeyCode.Enter`, `KeyCode.Key0..Key9`, `KeyCode.LeftShift`, `KeyCode.Up/Down/Left/Right`).
  - **CRITICAL `get_char_pressed()` Trap:** Does **NOT** consume a queue (cached per-frame). Never write `while (c := get_char_pressed()):` (infinite loop)—call at most once per frame!
- **Mouse:** `get_mouse_buttons_down()`, `get_mouse_buttons_pressed()`, `get_mouse_buttons_released()` → `set[MouseButton]` (`MouseButton.Left`, `Right`, `Middle`).
  - `get_mouse_position() -> Vec2` (logical coords), `get_mouse_position_local() -> Vec2` (`[-1, 1]`), `get_mouse_wheel() -> Vec2`.
  - **CRITICAL `get_mouse_delta_position()`:** Returns **normalized** delta `prev_local - cur_local` in `[-2, 2]`, NOT pixels! For FPS mouse-look, use `examples.PlayerCamera` or diff `get_mouse_position()` across frames.
  - Cursor/Touch: `set_cursor_grab(bool)`, `show_mouse(bool)`, `touches()`, `touches_local()`, `is_mobile()`.

### Assets & Audio
- Asset root defaults to CWD; optionally call `set_pc_assets_folder("assets")` *(once set, `..` and absolute paths raise `ValueError`)*.
- **`Image` (`.png`, `.jpg`, `.webp`):** `Image(path)`, `Image.gen_image_color(w, h, color)`, `Image.from_bytes(raw_rgba8, w, h)` *(raw RGBA8 ONLY, not PNG/JPEG — for encoded bytes use `FileData.from_raw_bytes(b).to_Image()`)*. Helpers: `get_pixel(x, y) -> Color`, `set_pixel(x, y, color)`, `slice(x1, y1, x2, y2)`, `flip_vertical()`, `to_texture()`, `to_png() -> FileData` *(save with `write_to_file(img.to_png(), "out.png")`)*.
- **`Texture2D`:** Construct with `Texture2D(img)`, `img.to_texture()`, `file_data.to_Texture2D()`, or `Texture2D.from_rgba8(w, h, raw_bytes)` *(NO `Texture2D.from_image()`!)*. Filtering: `tex.set_filter(FilterMode.Nearest | FilterMode.Linear)`.
  - **Property vs Method trap:** `img.width` / `img.height` are **`int` properties**; `tex.width()` / `tex.height()` are **`float` methods**!
- **`Font` (`.ttf`):** `Font(path)` or `file_data.to_font()`.
- **`Sound` (`.wav`, `.mp3`):** No `Sound(path)` constructor and no top-level `load_sound()`. Use `s = Sound.load_sound(path)` or `file_data.to_Sound()`. Play via `s.play_sound_once()` or `s.play_sound(PlaySoundParams(looped=False, volume=0.5))`.

### Futures & Loading Screens
- Non-blocking loading: `Status` (`Status.Pending`, `Status.Done`) is exported by `from pyroquad import *` (or `from pyroquad import Status`).
  ```python
  fut = load_file_future("sprite.png")  # or download_file_future(url)
  # inside game loop:
  res = fut.poll()                      # returns FileData | Status.Pending (or fut.wait())
  if res is not Status.Pending:
      tex = res.to_Texture2D()          # also .to_Image(), .to_Sound(), .to_font()
  ```
- Batch loading UI (preferred, works in WASM):
  ```python
  files = examples.loading_screen_future(
      load_file_future, ["a.png", "b.wav"], message="Loading", show_rotating_square=True
  )
  ```
  *(Sync alternative: `examples.loading_screen(func=Image, args_list=["a.png", "b.png"], message="Loading")`.)*

---

## WASM / Browser & Known Limitations
- **WASM (Pyodide):** Requires Chrome 137+ (JSPI) and `<canvas id="glcanvas">`. Sync game loops work unchanged. Prefer `*_future` downloads; `load_file`/`write_to_file` use in-memory MEMFS; `fullscreen=True` waits for first user gesture; no `multiprocessing` or OS threads; omit `examples.limit_fps()` when V-Sync is on.
- **Unimplemented / Stub Caveats:** `InternalGL.Geometry` and `InternalGL.GlPipeline` have no Python constructors (use `Mesh.from_file_data(FileData.from_raw_bytes(...))` for procedural 3D meshes); `build_texture_atlas()` is currently broken/non-functional. Some `.pyi` docstrings cite stale methods (`Texture2D.from_image`, `Material.stop_using`, `ColliderOptions.*`, `Vec3.ZERO()`, `Cube(pos=...)`) — follow this guide instead.

---

## Top First-Try Pitfalls Checklist
1. **3D property names:** Constructor uses `position=`/`rotation=`, properties are **`.pos`/`.rot`** (and no `.color` setter). Wrong names silently write to `__dict__`!
2. **Never mutate `Color.*` constants** (`Color.RED` etc. are shared mutable singletons).
3. **`draw_text` vs `draw_multiline_text`:** Swapped `color` / `font_size` order — always use keyword args.
4. **`Camera2D.from_display_rect`:** Takes corners `(x1, y1, x2, y2)` and returns negative `zoom.y` (upside down on screen until you negate `zoom.y`).
5. **`RenderTarget.texture` is upside down** on screen — flip V (`1.0 - uv.y`) or flip quad scale.y.
6. **`high_dpi=True` is default:** Use `screen_width()`/`screen_height()` or a virtual `Camera2D`, never hardcoded `window_width`/`window_height`.
7. **`next_frame()` defaults to `physics_step=0.0`** (collision only) — pass `next_frame(min(get_delta_time(), 1/30))` to simulate physics.
8. **Pass `collider_type=Collider.DYNAMIC(...)` in the constructor** (not via `set_collider()` later).
9. **`draw_all_objects()` only draws 3D objects**; call `.draw()` or `batch_draw_shapes()` for 2D.
10. **Never capture `obj` in a `tick(fn)` closure** (causes permanent GC leak; use the `obj` arg).
11. **`get_char_pressed()` does not drain a queue** — never loop `while get_char_pressed():`.
12. **`get_screen_data()`** must be called **before** `next_frame()`, and rows are bottom-up (`.flip_vertical()`).

---

## Complete Minimal 3D Physics + 2D HUD Example
```python
import math
from pyroquad import *

activate_engine(Config(window_title="3D Physics + HUD", window_width=960, window_height=600))
prevent_quit()

floor = Cube(position=Vec3(0, -0.5, 0), scale=Vec3(20, 1, 20), color=Color.GRAY, collider_type=Collider.FIXED())
balls = [
    Sphere(position=Vec3(0, 5, 0), scale=Vec3.splat(1.0), color=Color.ORANGE,
           collider_type=Collider.DYNAMIC(restitution=0.7))
]
cam3d = Camera3D(position=Vec3(0, 5, 10), target=Vec3.ZERO, fovy=math.radians(45.0))

while not is_quit_requested():
    dt = min(get_delta_time(), 1.0 / 30.0)
    if KeyCode.Space in get_keys_pressed():
        balls[0].physics.apply_impulse(Vec3(0, 6, 0))

    cam3d.set_camera()
    draw_grid(20, 1.0, Color.YELLOW, Color.DARK_GRAY)
    draw_all_objects()

    set_default_camera()
    draw_text(f"Ball Y: {balls[0].pos.y:.2f} | FPS: {get_fps()}", 16, 28, color=Color.WHITE, font_size=24)

    next_frame(dt)
    examples.limit_fps(60)
```

## Debugging & Resources
- **GitHub Repo:** https://github.com/Ludwig-000/pyroquad
- **Examples:** `src/python/pyroquad/examples/` (`PlayerCamera.py`, `LoadingScreen.py`, `Utils.py`, `ExampleGame_/`) and `src/python/pyroquad/shaders/color_grading.py`.
- **Type Stubs:** Installed package under `pyroquad/_pyroquad/` (`__init__.pyi`, `ColorMod.pyi`, `futures.pyi`, `InternalGL.pyi`).
