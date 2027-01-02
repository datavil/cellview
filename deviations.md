# Deviations from Cellestial

Every plot cellview draws otherwise than Cellestial does when it is asked for the same without any
options. Add a row in the same commit that introduces one. The exported script writes each out, so it
draws what the window shows.

| Topic | Cellestial | cellview | Why | Decided |
|---|---|---|---|---|
| Axes of a map | whole axes (`axis_type=None`) | short arrows in the corner (`axis_type="arrow"`), also for density, genes side by side and co-expression; not in 3D, which has none | the numbers on the axes of a UMAP mean nothing | user, 2026-12-29 |
| Names on a map | `halo_width=0.5` | `halo_width=1` | the halo was too thin to set the names off from the cells | user, 2026-12-29 |
| Outlined cells | `alpha=0.7` unless given | `alpha=1` | the panel says an opacity of 1, and switching the outline on should not change it | before this list |
| Box plot | the cells as points over the boxes | boxes only | the outliers would be drawn twice | before this list |
| Marker genes plot | 20 genes a group | 10 | room for the names in a tab | before this list |
| Dot plot, heatmap, matrix, stacked violins and tracks of markers | 5 genes a group, one that marks two groups twice | 3 a group, each gene once, with the first | room for the names in a tab | before this list |
| A lit group on a split map | every cell grey in each panel, and panels without the group are left out (`calculate_per_facet=False`) | each panel greys its own cells, and all panels are kept (`calculate_per_facet=True`) | a condition with none of a group has to be seen to have none | user, 2026-12-31 |
| Spatial plots | points only, on an Atlas: `cl.spatial` has the image but reads only AnnData and SpatialData | the image of the tissue under the points, if there is one section | the points say little without the tissue they lie in | user, 2027-01-02 |
