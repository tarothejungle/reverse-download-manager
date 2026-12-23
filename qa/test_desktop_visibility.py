import unittest

from PIL import Image, ImageDraw

from desktop_visibility import focus_edges


class FocusVisibilityTests(unittest.TestCase):
    def test_clipped_edge_fails_even_when_bounds_are_inside_window(self):
        for scale in [1.0, 1.25, 2.5]:
            for color in [(158, 79, 8), (252, 176, 126)]:
                image = Image.new("RGB", (round(320 * scale), round(220 * scale)), (59, 40, 23))
                rect = tuple(round(value * scale) for value in (30, 50, 280, 140))
                ImageDraw.Draw(image).rectangle(rect, outline=color, width=max(2, round(2 * scale)))
                self.assertEqual(focus_edges(image, rect, scale, color), {"top": True, "bottom": True})
                ImageDraw.Draw(image).rectangle((0, round(125 * scale), image.width, image.height), fill=(59, 40, 23))
                self.assertEqual(focus_edges(image, rect, scale, color), {"top": True, "bottom": False})

    def test_unfocused_control_does_not_pass_on_its_neutral_border(self):
        image = Image.new("RGB", (320, 220), (253, 249, 243))
        rect = (30, 50, 280, 140)
        ImageDraw.Draw(image).rectangle(rect, outline=(133, 112, 90), width=2)
        self.assertEqual(focus_edges(image, rect, 1, (158, 79, 8)), {"top": False, "bottom": False})


if __name__ == "__main__":
    unittest.main()
