# Starter city layout

[`city.v1.json`](city.v1.json) defines the starter city layout for the world viewer.
`schema_version` identifies the format and `layout_version` is the integer revision
of the layout. Increment `layout_version` when editing the layout.

The open locations are listed in realm default order. Their IDs are exact,
case-sensitive realm names, with Plaza first as the default spawn. Turkish labels
live in `name_tr`. Each location belongs to a district in its region.

`planet_lat_lon` is latitude and longitude in degrees. Within a region,
`visual.anchor_xz` is the center of an axis-aligned footprint in local X/Z meters,
and `footprint_m` gives its width and depth along those axes.

`day_length_ticks` gives the proposed visual day length of 288 ticks. `open_hours`
uses 24-hour local world time as `[start, end)`, with `null` for no listed hours.
Hours, affordances, and neighbors are viewer metadata. The locked regions and
their awake-agent thresholds are proposals for a future ADR. The realm runs
from its configured locations and does not load this manifest at runtime.
