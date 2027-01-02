"""What the analysis shown did, in words for the methods of a paper.

`written` goes by what the analysis was run with and what came of it, never by the settings in
the panel, which may be changed since. A new step of the analysis needs its words here, and what
cannot be known here is said in `left`, for the user to add.
"""

from __future__ import annotations

from cellview_combine import FEWEST

# What is cited in the text, by the key it has there.
WORKS = {
    "satija": ("Satija et al., 2015", "Satija R, et al. (2015). Spatial reconstruction of single-cell gene "
               "expression data. Nature Biotechnology 33, 495-502. https://doi.org/10.1038/nbt.3192"),
    "zheng": ("Zheng et al., 2017", "Zheng GXY, et al. (2017). Massively parallel digital transcriptional "
              "profiling of single cells. Nature Communications 8, 14049. https://doi.org/10.1038/ncomms14049"),
    "stuart": ("Stuart et al., 2019", "Stuart T, et al. (2019). Comprehensive integration of single-cell data. "
               "Cell 177, 1888-1902. https://doi.org/10.1016/j.cell.2019.05.031"),
    "wolock": ("Wolock et al., 2019", "Wolock SL, et al. (2019). Scrublet: computational identification of cell "
               "doublets in single-cell transcriptomic data. Cell Systems 8, 281-291. "
               "https://doi.org/10.1016/j.cels.2018.11.005"),
    "korsunsky": ("Korsunsky et al., 2019", "Korsunsky I, et al. (2019). Fast, sensitive and accurate integration "
                  "of single-cell data with Harmony. Nature Methods 16, 1289-1296. "
                  "https://doi.org/10.1038/s41592-019-0619-0"),
    "mcinnes": ("McInnes et al., 2018", "McInnes L, et al. (2018). UMAP: uniform manifold approximation and "
                "projection for dimension reduction. arXiv 1802.03426. https://doi.org/10.48550/arXiv.1802.03426"),
    "maaten": ("van der Maaten and Hinton, 2008", "van der Maaten L, Hinton G (2008). Visualizing data using t-SNE. "
               "Journal of Machine Learning Research 9, 2579-2605. "
               "https://www.jmlr.org/papers/v9/vandermaaten08a.html"),
    "traag": ("Traag et al., 2019", "Traag VA, et al. (2019). From Louvain to Leiden: guaranteeing well-connected "
              "communities. Scientific Reports 9, 5233. https://doi.org/10.1038/s41598-019-41695-z"),
    "tirosh": ("Tirosh et al., 2016", "Tirosh I, et al. (2016). Dissecting the multicellular ecosystem of "
               "metastatic melanoma by single-cell RNA-seq. Science 352, 189-196. "
               "https://doi.org/10.1126/science.aad0501"),
    "haghverdi": ("Haghverdi et al., 2016", "Haghverdi L, et al. (2016). Diffusion pseudotime robustly "
                  "reconstructs lineage branching. Nature Methods 13, 845-848. https://doi.org/10.1038/nmeth.3971"),
    "badia": ("Badia-i-Mompel et al., 2022", "Badia-i-Mompel P, et al. (2022). decoupleR: ensemble of "
              "computational methods to infer biological activities from omics data. Bioinformatics Advances 2, "
              "vbac016. https://doi.org/10.1093/bioadv/vbac016"),
    "schubert": ("Schubert et al., 2018", "Schubert M, et al. (2018). Perturbation-response genes reveal "
                 "signaling footprints in cancer gene expression. Nature Communications 9, 20. "
                 "https://doi.org/10.1038/s41467-017-02391-6"),
    "muller": ("Müller-Dott et al., 2023", "Müller-Dott S, et al. (2023). Expanding the coverage of regulons from "
               "high-confidence prior knowledge for accurate estimation of transcription factor activities. "
               "Nucleic Acids Research 51, 10934-10949. https://doi.org/10.1093/nar/gkad841"),
    "cellxgene": ("CZI Cell Science Program et al., 2025", "CZI Cell Science Program, et al. (2025). CZ CELLxGENE "
                  "Discover: a single-cell data platform for scalable exploration, analysis and modeling of "
                  "aggregated data. Nucleic Acids Research 53, D886-D900. https://doi.org/10.1093/nar/gkae1142"),
}
# How each way to find variable genes is called, and the work it is from.
FLAVORS = {"seurat": ("Seurat", "satija"), "cell_ranger": ("Cell Ranger", "zheng"),
           "seurat_v3": ("Seurat v3", "stuart")}
# More genes of a set than this are counted and not named.
MOST_NAMED = 12


def listed(names: list[str], word: str = "and") -> str:
    """Names as a sentence has them."""
    return f" {word} ".join([", ".join(names[:-1]), names[-1]] if len(names) > 1 else names)


def many(count: int, one: str) -> str:
    return f"{count:,} {one}" + ("" if count == 1 else "s")


class Text:
    """The text as it is written, with the works it cites, each once and in their order."""

    def __init__(self) -> None:
        self.paragraphs, self.cited = [], []

    def cite(self, *keys: str) -> str:
        self.cited += [key for key in keys if key not in self.cited]
        return "; ".join(WORKS[key][0] for key in keys)

    def add(self, *sentences: str | None) -> None:
        if said := [s for s in sentences if s]:
            self.paragraphs.append(" ".join(said))


def written(data, p: dict) -> dict:
    """The text about the analysis some `Dataset` shows, run with the settings `p`."""
    text = Text()
    _downloaded(text, data)
    _combined(text, data)
    _side(text, data)
    _subset(text, data)
    if data.counts is not None:
        _quality(text, data, p)
    _clusters(text, data, p)
    _further(text, data)
    version = data.atlas.metadata()["cytoplex_version"]
    text.add(f"The analysis was run in cellview with Cytoplex {version}. Every step that draws random numbers "
             "started from the seed 0.")
    references = [*_data_paper(data), *(WORKS[key][1] for key in text.cited)]
    return {"paragraphs": text.paragraphs, "references": references, "left": _left(data)}


def _downloaded(text: Text, data) -> None:
    """Which public dataset it is."""
    if not (source := data.downloaded):
        return
    whose = f"of {source['paper']}" if source["paper"] else (
        f"of the collection “{source['collection']}” ({source['page']})")
    text.add(f"The data are the dataset “{source['title']}” {whose}, downloaded from CELLxGENE Discover "
             f"({text.cite('cellxgene')}) on {source['day']} (dataset version {source['version']}).")


def _data_paper(data) -> list[str]:
    """The paper of a public dataset, as the list there has it: without its title."""
    source = data.downloaded
    if not source or not source["paper"] or not source["doi"]:
        return []
    return [f"{source['paper']}. https://doi.org/{source['doi']}"]


def _combined(text: Text, data) -> None:
    """Which samples were made into one dataset, and what was left out of them."""
    if not data.combined:
        return
    samples = data.combined["samples"]
    empty = sum(one["empty"] for one in samples)
    raw = sum(one["empty"] > 0 for one in samples)
    which = "" if raw == len(samples) else f" of the {many(raw, 'unfiltered sample')}"
    text.add(
        f"The raw counts of {len(samples)} samples ({listed([one['name'] for one in samples])}) were combined.",
        f"Barcodes{which} with fewer than {FEWEST} genes detected were left out as empty droplets "
        f"({empty:,} barcodes)." if empty else None,
        f"Only the {data.combined['genes']:,} genes found in every sample were kept."
        if data.combined["genes"] < data.combined["most"] else None)


def _side(text: Text, data) -> None:
    """Whether X or .raw was analysed, where the file has both and the user chose."""
    if data.sides:
        x, raw = (f"{one['kind']} of {one['genes']:,} genes" for one in data.sides)
        text.add(f"The file has {x} in X and {raw} in .raw. Those in {'.raw' if data.from_raw else 'X'} were used.")


def _subset(text: Text, data) -> None:
    """Which cells these are, where they are not all of the file."""
    if data.subset is None:
        return
    states = {one["id"]: one for one in data.subsets()}
    state = data._the_subset(data.subset)
    groups = f"the {'group' if len(state['groups']) == 1 else 'groups'} {listed(state['groups'])} of {state['column']}"
    of = states.get(state["of"])
    whole = f"the subset {of['name']}" if of else "all cells"
    text.add(f"A subset of {state['cells']:,} of the {data.cells_in_file:,} cells in the file ({groups}, as found in "
             f"{whole}) was analysed on its own, starting from the values in the file.")


def _quality(text: Text, data, p: dict) -> None:
    genes, why = [], []
    if (p["min_genes"] or 0) > 0:
        genes.append(f"fewer than {int(p['min_genes']):,}")
    if p["max_genes"] is not None:
        genes.append(f"more than {int(p['max_genes']):,}")
    if genes:
        why.append(f"{listed(genes, 'or')} genes detected")
    if p["max_mito"] is not None:
        why.append(f"more than {float(p['max_mito']):g}% of their counts from mitochondrial genes (those whose "
                   f"names start with {listed(data.mito_begins() or ['MT-'], 'or')})")
    removed = f"Cells with {', or with '.join(why)}, were removed." if len(why) > 1 else (
        f"Cells with {why[0]} were removed." if why else None)
    doublets = None
    if p["doublets"] is not None:
        within = f" within each {p['doublet_batch']}" if p["doublet_batch"] else ""
        found = data.doublets_found()
        fate = "removed" if p["remove_doublets"] else "marked and kept"
        came = f"{found:,} found {'was' if found == 1 else 'were'} {fate}" if found else "none was found"
        doublets = (f"Doublets were looked for{within} with Scrublet ({text.cite('wolock')}) at an expected rate "
                    f"of {float(p['doublets']):g}%; {'the ' if found else ''}{came}.")
    read, kept = data.raw.count_cells(), data.atlas.count_cells()
    cells = f"This left {kept:,} of {read:,} cells." if kept < read else f"All {read:,} cells were kept."
    few = None
    if p["min_cells"]:
        there, left = len(data.raw_genes()), data.atlas.count_features()
        few = (f"Genes detected in fewer than {int(p['min_cells']):,} of these cells were removed, which left "
               f"{left:,} of {there:,} genes.")
    text.add(removed, doublets, cells, few)


def _clusters(text: Text, data, p: dict) -> None:
    if data.counts is not None:
        start = ("The counts of each cell were scaled to a total of 10,000 and log-transformed (the natural "
                 "logarithm of one plus the value).")
    else:
        start = ("The analysis started from the log-normalised values that came with the data, of "
                 f"{data.raw.count_cells():,} cells and {len(data.raw_genes()):,} genes, none of which were removed.")
    # What the store has, as there can be fewer than were asked for.
    marked = int(data.atlas.features.to_polars()["highly_variable"].sum())
    width = next(e["width"] for e in data.schema["embeddings"] if e["name"] == "X_pca")
    flavor, work = FLAVORS[p["flavor"]]
    batch = p["batch"]
    of = ", on the raw counts" if p["flavor"] == "seurat_v3" else ""
    within = f", within each {batch} and then combined" if batch else ""
    text.add(
        start,
        f"The {marked:,} most variable genes were chosen by the method of {flavor} ({text.cite(work)}){of}{within}.",
        f"On their log-transformed values, centred but not scaled, {width} principal components were computed.",
        f"The components were corrected for {batch} with Harmony ({text.cite('korsunsky')})." if batch else None,
    )
    near = data.sizes(p)[2]
    metric = {"euclidean": "Euclidean", "cosine": "cosine"}[p["metric"]]
    clusters = data.atlas.pull("leiden").drop_nulls().n_unique()
    text.add(
        f"The {near} nearest neighbours of each cell, itself counted as one, were found by {metric} distance in "
        f"the {'corrected ' if batch else ''}components.",
        f"On the graph of these neighbours, the cells were laid out with UMAP ({text.cite('mcinnes')}) at a minimum "
        f"distance of {float(p['min_dist']):g}, and clustered with the Leiden algorithm ({text.cite('traag')}) at a "
        f"resolution of {float(p['resolution'])}, which gave {many(clusters, 'cluster')}.",
        f"The cells were also laid out with t-SNE ({text.cite('maaten')}) from the "
        f"{'corrected ' if batch else ''}components, by {metric} distance and at a perplexity of "
        f"{data.tsne_perplexity():g}." if data.made_tsne() else None,
    )


def _further(text: Text, data) -> None:
    """What was made of the clusters since."""
    said = []
    for one in data.split.values():
        base = one["base"]
        given = data.names.get(base, {})
        for step in data.splits[base]["steps"]:
            groups = [g + (f" ({given[g]})" if given.get(g) else "") for g in step["groups"]]
            which = "Cluster" if base == "leiden" else f"Group ({base})"
            which += "s" if len(groups) > 1 and base == "leiden" else ""
            said.append(f"{which} {listed(groups)} {'were' if len(groups) > 1 else 'was'} clustered again apart from "
                        f"the other cells, on the same graph, with the Leiden algorithm at a resolution of "
                        f"{float(step['resolution'])}, which gave {len(step['made'])} groups.")
    text.add(*said)

    said = []
    for score in data.scored:
        if "code" not in score:
            continue
        if score["columns"] != [score["name"]]:
            said.append(f"The phase of the cell cycle was told by {score['found']} genes of S and G2/M phase "
                        f"({text.cite('tirosh')}), scored in the same way: a cell is of the phase with the higher "
                        "score, or of G1 where both are below zero.")
        else:
            genes = data._found(data.scores[score["name"]])[0]
            names = listed(genes) if len(genes) <= MOST_NAMED else many(len(genes), "gene")
            said.append(f"The score “{score['name']}” is of {names}.")
    if said:
        text.add(f"Cells were scored for sets of genes by the mean of their log-normalised values, less that of "
                 f"genes drawn at random among those of a like mean ({text.cite('satija')}).", *said)

    if data.ordered:
        root, group = data.trajectory["root"], data.ordered["group"]
        start = f"the cell {root}" + (f", of the group {group}" if group else "")
        text.add(f"Cells were put in order by diffusion pseudotime ({text.cite('haghverdi')}) on the graph of "
                 f"neighbours, starting from {start}.")

    for key, what, work in (("progeny", "pathways", "schubert"), ("collectri", "transcription factors", "muller")):
        made = [a["name"] for a in data.active if a["key"] == key and a["column"]]
        if made:
            source = "PROGENy" if key == "progeny" else "CollecTRI"
            text.add(f"The activity of {what} ({listed(made)}) was told in each cell from the genes of {source} "
                     f"({text.cite(work)}) with a univariate linear model, as in decoupler ({text.cite('badia')}).")


def _left(data) -> list[str]:
    """What a methods section needs and only the user knows."""
    left = ["How the cells were sequenced and the reads counted, which the paper of the dataset says."
            if data.downloaded else
            "Where the cells came from, how they were sequenced, and how the reads were counted."]
    if data.counts is None:
        left.append("How the values were normalised before: the file has no raw counts to tell it by.")
    if data.named or any(data.splits[one["base"]]["names"] for one in data.split.values()):
        left.append("How you decided what each group is called, such as by marker genes or CellTypist.")
    if data.subset is not None:
        left.append("How the groups were found that the subset was made of.")
    if data.picked:
        left.append("How you chose the groups you drew on a map.")
    left.append("The test behind any marker genes or comparison you show, as it is chosen with the plot.")
    return left
