"""Design kit checks: generated files current, format helpers agree (TS, QML JS)."""
import json
import copy
import hashlib
import struct
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
CASES = json.loads((ROOT / "design/format-cases.json").read_text(encoding="utf-8"))
sys.path.insert(0, str(ROOT / "design"))
import generate

RUNNER = """
const cases = JSON.parse(require('fs').readFileSync(process.argv[3], 'utf8'));
const f = require(process.argv[2]);
const out = [];
for (const [n, want] of cases.size) out.push(['size', n, f.formatSize(n), want]);
for (const [n, want] of cases.count) out.push(['count', n, f.formatCount(n), want]);
for (const [n, style, want] of cases.duration) out.push(['duration', n, f.formatDuration(n, style), want]);
for (const [t, now, offset, want] of cases.relative) out.push(['relative', t, f.formatRelative(t, now, offset), want]);
console.log(JSON.stringify(out));
"""


class DesignTests(unittest.TestCase):
    def test_egui_font_instances_have_the_documented_weights_and_hashes(self):
        root = ROOT / "design/fonts"
        hashes = json.loads((root / "egui-weights.json").read_text())
        for name, expected in hashes.items():
            self.assertEqual(hashlib.sha256((root / name).read_bytes()).hexdigest(), expected, name)
        for name, weight in [("InterMedium.ttf", 500), ("InterSemibold.ttf", 600)]:
            data = (root / name).read_bytes()
            count = struct.unpack_from(">H", data, 4)[0]
            tables = {}
            for index in range(count):
                tag, checksum, offset, size = struct.unpack_from(">4sIII", data, 12 + index * 16)
                tables[tag] = (offset, size)
            self.assertNotIn(b"fvar", tables, "egui needs an actual static instance")
            self.assertEqual(struct.unpack_from(">H", data, tables[b"OS/2"][0] + 4)[0], weight)

    def test_small_text_and_badges_pass_aa_on_every_component_surface(self):
        tokens = json.loads((ROOT / "design/tokens.json").read_text())
        for theme in ("light", "dark"):
            neutral = tokens["neutral"][theme]
            surfaces = [neutral[name] for name in ("bg", "panel", "sunken", "hover")]
            pairs = [(neutral[name], surfaces) for name in ("text", "muted")]
            for name, ink in generate.status_inks(tokens, theme).items():
                pairs.append((ink, surfaces + [tokens["status"][theme][f"{name}-soft"]]))
            for app, accent in tokens["accent"].items():
                pairs.append((generate.accent_ink(tokens, app, theme), surfaces + [accent["soft"][theme]]))
            for foreground, backgrounds in pairs:
                for background in backgrounds:
                    with self.subTest(theme=theme, foreground=foreground, background=background):
                        self.assertGreaterEqual(generate.contrast(foreground, background), 4.5)

    def test_validation_rejects_low_contrast_metadata(self):
        tokens = json.loads((ROOT / "design/tokens.json").read_text())
        shortcuts = json.loads((ROOT / "design/shortcuts.json").read_text())
        broken = copy.deepcopy(tokens)
        broken["neutral"]["light"]["muted"] = tokens["neutral"]["light"]["faint"]
        errors, _ = generate.validate(broken, shortcuts, "")
        self.assertTrue(any("muted on bg" in error for error in errors), errors)

    def test_components_use_readable_foregrounds(self):
        css = (ROOT / "design/css/components.css").read_text()
        for name in ("ok", "warn", "danger", "accent"):
            self.assertIn(f".badge.{name} {{ background: var(--{name}-soft); color: var(--{name}-ink);", css)
        self.assertIn(".key-or { color: var(--muted);", css)
        self.assertNotIn("color: var(--faint); font-size:", css)
        dart = (ROOT / "design/dart/arcade_widgets.dart").read_text()
        for name in ("ok", "warn", "danger", "accent"):
            self.assertIn(f"ArcadeTone.{name} => (fg: c.{name}Ink,", dart)

    def test_generated_files_are_current(self):
        result = subprocess.run([sys.executable, str(ROOT / "design/generate.py"), "--check"], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)

    def run_js(self, source: str):
        node = shutil.which("node")
        if not node:
            self.skipTest("node is not installed")
        with tempfile.TemporaryDirectory() as tmp:
            module = Path(tmp) / "format.cjs"
            module.write_text(source + "\nmodule.exports = { formatSize, formatCount, formatDuration, formatRelative };\n", encoding="utf-8")
            runner = Path(tmp) / "run.cjs"
            runner.write_text(RUNNER, encoding="utf-8")
            result = subprocess.run([node, str(runner), str(module), str(ROOT / "design/format-cases.json")], capture_output=True, text=True, check=True)
        for kind, given, got, want in json.loads(result.stdout):
            self.assertEqual(got, want, f"{kind}({given})")

    def test_qml_format_matches_the_cases(self):
        source = (ROOT / "design/qml/Arcade/Format.js").read_text(encoding="utf-8").replace(".pragma library", "")
        self.run_js(source)

    def test_typescript_format_matches_the_cases(self):
        # format.ts uses only erasable annotations: strip them the same way.
        sys.path.insert(0, str(ROOT / "design"))
        import generate
        source = generate.emit_qml_format((ROOT / "design/css/format.ts").read_text(encoding="utf-8")).replace(".pragma library", "")
        self.run_js(source)


# Motion spec v2 (STANDARD.md §4.1): the exact values every toolkit carries.
MOTION_V2 = {
    "overlay-in": 160, "overlay-out": 100, "overlay-from-scale": 0.97,
    "popover-in": 140, "popover-in-min": 125, "popover-in-max": 160, "popover-from-scale": 0.96,
    "press": 120, "press-scale": 0.97, "hover-in": 80, "keyboard": 0,
    "ease-out": "cubic-bezier(0.23, 1, 0.32, 1)",
}
MOTION_V1 = {"fast": 120, "base": 180, "slow": 260, "easing": "cubic-bezier(0.2, 0, 0, 1)",
             "tooltip-delay": 500, "toast": 5000, "copied": 1500}


def spring_response(stiffness, damping, mass, dt=1e-4, seconds=1.0, band=0.02):
    """Step response of the continuous spring (Flutter SpringDescription, Rust): (settle s, overshoot)."""
    x = v = t = peak = 0.0
    settle = None
    while t < seconds:
        v += (stiffness * (1 - x) - damping * v) / mass * dt
        x += v * dt
        t += dt
        peak = max(peak, x)
        settle = None if abs(1 - x) > band else (settle if settle is not None else t)
    return settle, peak - 1


def qml_spring_response(spring, damping, seconds=1.0, band=0.02):
    """Qt's SpringAnimation (qquickspringanimation.cpp): 16 ms steps, v += spring*diff - damping*v."""
    x = v = peak = 0.0
    settle = None
    for step in range(int(seconds / 0.016)):
        v = v + spring * (1 - x) - damping * v
        x += v * 0.016
        peak = max(peak, x)
        t = (step + 1) * 0.016
        settle = None if abs(1 - x) > band else (settle if settle is not None else t)
    return settle, peak - 1


class MotionV2Tests(unittest.TestCase):
    def setUp(self):
        self.tokens = json.loads((ROOT / "design/tokens.json").read_text(encoding="utf-8"))
        self.motion = self.tokens["motion"]

    def test_motion_v2_tokens_have_the_spec_values(self):
        for name, value in MOTION_V2.items():
            self.assertEqual(self.motion.get(name), value, name)

    def test_motion_v1_tokens_are_unchanged(self):
        for name, value in MOTION_V1.items():
            self.assertEqual(self.motion[name], value, name)

    def test_spring_settles_in_about_200ms_without_overshoot(self):
        spring = self.motion["spring"]
        self.assertEqual(spring["settle"], 200)
        self.assertEqual(spring["max-overshoot"], 0.04)
        settle, overshoot = spring_response(spring["stiffness"], spring["damping"], spring["mass"])
        self.assertLessEqual(overshoot, spring["max-overshoot"])
        self.assertAlmostEqual(settle, spring["settle"] / 1000, delta=0.025)
        qml = spring["qml"]
        settle, overshoot = qml_spring_response(qml["spring"], qml["damping"])
        self.assertLessEqual(overshoot, spring["max-overshoot"])
        self.assertAlmostEqual(settle, spring["settle"] / 1000, delta=0.025)

    def test_validation_rejects_a_bouncy_spring_and_animated_keyboard(self):
        bad = copy.deepcopy(self.tokens)
        bad["motion"]["spring"]["damping"] = 10
        self.assertTrue(any("spring" in e for e in generate.validate_motion(bad)))
        bad = copy.deepcopy(self.tokens)
        bad["motion"]["keyboard"] = 80
        self.assertTrue(any("keyboard" in e for e in generate.validate_motion(bad)))
        bad = copy.deepcopy(self.tokens)
        bad["motion"]["popover-in"] = 200
        self.assertTrue(any("popover-in" in e for e in generate.validate_motion(bad)))
        self.assertEqual(generate.validate_motion(self.tokens), [])

    def test_every_toolkit_carries_motion_v2(self):
        css = (ROOT / "design/css/arcade.css").read_text(encoding="utf-8")
        for line in ("--dur-overlay-in: 160ms;", "--dur-overlay-out: 100ms;", "--dur-popover-in: 140ms;",
                     "--dur-press: 120ms;", "--dur-hover-in: 80ms;", "--dur-spring: 200ms;",
                     "--ease-out: cubic-bezier(0.23, 1, 0.32, 1);", "--scale-overlay-from: 0.97;",
                     "--scale-popover-from: 0.96;", "--scale-press: 0.97;", "html[data-motion=\"reduced\"]",
                     "--dur-fast: 120ms; --dur-base: 180ms; --dur-slow: 260ms; --ease: cubic-bezier(0.2, 0, 0, 1);"):
            self.assertTrue(line in css, line)
        qml = (ROOT / "design/qml/Arcade/Theme.qml").read_text(encoding="utf-8")
        for line in ("readonly property int durationOverlayIn: reducedMotion ? 0 : 160",
                     "readonly property int durationOverlayOut: reducedMotion ? 0 : 100",
                     "readonly property int durationPopoverIn: reducedMotion ? 0 : 140",
                     "readonly property int durationPress: reducedMotion ? 0 : 120",
                     "readonly property int durationHoverIn: reducedMotion ? 0 : 80",
                     "readonly property real overlayFromScale: 0.97", "readonly property real popoverFromScale: 0.96",
                     "readonly property real pressScale: 0.97",
                     "readonly property var easeOut: [0.23, 1, 0.32, 1, 1, 1]",
                     "readonly property real springSpring: 6.5", "readonly property real springDamping: 0.5",
                     "readonly property int durationFast: reducedMotion ? 0 : 120"):
            self.assertTrue(line in qml, line)
        dart = (ROOT / "design/dart/arcade_theme.dart").read_text(encoding="utf-8")
        for line in ("static const Duration overlayIn = Duration(milliseconds: 160);",
                     "static const Duration overlayOut = Duration(milliseconds: 100);",
                     "static const Duration popoverIn = Duration(milliseconds: 140);",
                     "static const Duration press = Duration(milliseconds: 120);",
                     "static const Duration hoverIn = Duration(milliseconds: 80);",
                     "static const Curve easeOut = Cubic(0.23, 1, 0.32, 1);",
                     "static const double overlayFromScale = 0.97;", "static const double springStiffness = 600;",
                     "static const double springDamping = 44;", "static const double springMass = 1;",
                     "static const Curve easing = Cubic(0.2, 0, 0, 1);"):
            self.assertTrue(line in dart, line)
        rust = (ROOT / "crates/arcade-link/src/design/tokens.rs").read_text(encoding="utf-8")
        for line in ("pub const OVERLAY_IN_MS: u64 = 160;", "pub const OVERLAY_OUT_MS: u64 = 100;",
                     "pub const POPOVER_IN_MS: u64 = 140;", "pub const PRESS_MS: u64 = 120;",
                     "pub const HOVER_IN_MS: u64 = 80;", "pub const KEYBOARD_MS: u64 = 0;",
                     "pub const SPRING_SETTLE_MS: u64 = 200;",
                     "pub const EASE_OUT: [f32; 4] = [0.23, 1.0, 0.32, 1.0];",
                     "pub const OVERLAY_FROM_SCALE: f32 = 0.97;", "pub const POPOVER_FROM_SCALE: f32 = 0.96;",
                     "pub const PRESS_SCALE: f32 = 0.97;", "pub const SPRING_STIFFNESS: f32 = 600.0;",
                     "pub const SPRING_DAMPING: f32 = 44.0;", "pub const SPRING_MASS: f32 = 1.0;",
                     "pub const EASING: [f32; 4] = [0.2, 0.0, 0.0, 1.0];"):
            self.assertTrue(line in rust, line)


if __name__ == "__main__":
    unittest.main()
