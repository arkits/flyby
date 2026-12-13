# Jackson Hole, Wyoming

Real elevation and aerial photography for the simulator's mountains and
ground (GPU renderer).  Both sources are US federal government data in the
public domain.

| file | what | source |
|------|------|--------|
| `jackson_dem.bin` | 1280 × 1280 little-endian `u16`, decimetres above 1600 m; 62.5 m cells, ±40 km | USGS 3D Elevation Program (3DEP), `3DEPElevation/ImageServer` |
| `jackson_far.jpg` | 4096 × 4096 orthophoto, ±40 km (19.5 m/px) | USGS The National Map: Orthoimagery (USDA NAIP), `USGSImageryOnly/MapServer` |
| `jackson_near.jpg` | 4096 × 4096 orthophoto, ±8 km (3.9 m/px) | same |
| `jackson_close.jpg` | 4096 × 4096 orthophoto, ±2.56 km (1.25 m/px), stitched from four 2048 px exports | same |

All four are north-up squares in UTM zone 12N (NAD83, EPSG:26912) centred on
easting 518876.66 m, northing 4825717.14 m (43.5842° N, 110.7662° W), on the
valley floor south-west of Jackson Hole Airport.  The simulator's origin is
that point: world +x is east, +z is north, and the valley floor there
(1937 m) is height 0.  Rows run north to south.

The elevation grid is compiled in (`src/sim/terrain.rs`: the flight model and
collisions need it from the first frame).  The photographs are loaded at run
time: `scripts/build-web.sh` copies them to `web/terrain/` for the page to
fetch, and the native build reads them from this folder.
