# Golden data

Reference data produced by the C version in
[DGraphX](https://github.com/davidmiheev/DGraphX), used to check the port.
Nothing is here yet: the C side gains its headless dump in step 0.3 of
[`docs/STEPS.md`](../../docs/STEPS.md).

Planned layout:

```
tests/golden/
├── SOURCE                  # DGraphX commit the set was generated from
├── numeric/                # tessellation vertices, interpolation, solver grids (text)
└── images/                 # one PPM per variant and quality, plus text-region masks
```

Rules:

- Never edit goldens by hand. Regenerate them from DGraphX and update `SOURCE`
  in the same commit.
- Numbers compare with a relative tolerance of about 1e-9.
- Images compare with tolerance: for example, at most 1% of pixels may differ
  by more than 8 levels, with text regions masked.
- Write the file formats down here (step 0.3) before either side implements them.
