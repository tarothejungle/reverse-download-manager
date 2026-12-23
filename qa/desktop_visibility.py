"""Check painted focus edges, not only UIA's unclipped bounding rectangle."""


def focus_edges(image, rect, scale, color):
    image = image.convert("RGB")
    left, top, right, bottom = rect
    band = max(2, round(5 * scale))
    x_start = round(left + (right - left) * 0.25)
    x_end = round(right - (right - left) * 0.25)
    if x_end <= x_start:
        return {"top": False, "bottom": False}

    def edge(y):
        # Ignore rounded corners and tolerate GPU antialiasing. Each central
        # column still needs a painted outline near this edge of the control.
        hits = 0
        for x in range(x_start, x_end):
            if not 0 <= x < image.width:
                continue
            if any(max(abs(a - b) for a, b in zip(image.getpixel((x, row)), color)) <= 20
                   for row in range(max(0, round(y) - band), min(image.height, round(y) + band + 1))):
                hits += 1
        return hits / (x_end - x_start) >= 0.7

    return {"top": edge(top), "bottom": edge(bottom)}
