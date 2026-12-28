# The 3D art

Every icon, device, coin and effect piece in the app is modelled in code and rendered
with Blender's Cycles. Nothing here runs in a build: the rendered files are committed.

- `models.py`: the pieces, the light and the colours
- `render.py`: which pieces, from which side, how large
- `pack.py`: crops them into `packages/bmp_ui/assets/art/`, and packs the effect
  pieces and letters into `fx.webp` with `lib/src/art_atlas.g.dart`

To change something (Python 3.13, no Blender install needed, about 6 minutes on 4 cores):

```sh
python3.13 -m venv /tmp/art && /tmp/art/bin/pip install bpy scikit-image scipy pillow
ICONS=<flutter>/bin/cache/artifacts/material_fonts/MaterialIcons-Regular.otf
/tmp/art/bin/python tool/art/render.py /tmp/renders $ICONS Bangers-Regular.ttf
/tmp/art/bin/python tool/art/pack.py /tmp/renders Bangers-Regular.ttf
```

Names after the arguments of `render.py` render only those, `gear` or `coin_teal` for
example. The outlines of the plain icons come from Material Icons (Apache 2.0), the
letters from Bangers (OFL).

`turn.webp`, `turn_still.webp` and `rings.webp` are the logo and are not made here.
