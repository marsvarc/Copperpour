### Footprint polygons keep a repeated closing point in placement and refreshes (patch release)

A library polygon whose last point repeats its first (892 of KiCad 10.0.8's stock
footprints have one) now reaches KiCad with that point in `place_component`,
`update_footprints_from_library` and `update_pcb_from_schematic`'s replace. Before,
KiCad's API dropped it, so the saved board had one point fewer than the library and
KiCad's DRC reported `lib_footprint_mismatch` for the footprint. The polygon is sent as an
open outline with every point; the saved `fp_poly` is the one KiCad writes for the library
footprint, and it stays filled.

Until the board is saved and reopened, KiCad holds such a polygon as an open outline, and
its parity check (`SHAPE_LINE_CHAIN::CompareGeometry`) still tells it apart from the
library's closed one. So the PCB Editor's DRC may report `lib_footprint_mismatch` for a
footprint refreshed in this session; save the board and reopen it, then run DRC again.
`kicad-cli pcb drc` on the saved board reports nothing.

Footprints refreshed before this change keep three points: refresh them again (change
nothing) with KiCad's Update Footprints from Library, or with this tool once they have
another change.
