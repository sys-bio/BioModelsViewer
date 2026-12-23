# BioModels Viewer

Search the curated [BioModels](https://www.ebi.ac.uk/biomodels/) and look at a
model's metadata, statistics, interaction network, Antimony and SBML. It runs entirely in the
browser (Rust compiled to WebAssembly with [Leptos](https://leptos.dev)) and is
hosted on GitHub Pages: https://sys-bio.github.io/BioModelsViewer/

## Where the data comes from

- **Search:** the metadata index in
  [sys-bio/biomodels_cache](https://github.com/sys-bio/biomodels_cache)
  (`cache/biomodels_cache.json`), downloaded once and searched in the page.
- **Models:** the SBML files in
  [sys-bio/BiomodelsStore](https://github.com/sys-bio/BiomodelsStore).
- **Files made at deploy time:** the workflow clones the store and runs the
  `model_stats` tool (`src/bin/model_stats.rs`), which publishes beside the
  page `model_stats.json` (every model's statistics, for the search filters)
  and `sbml_files.json` (model id to SBML file name; the names vary). The site
  rebuilds weekly to keep both current. Run locally, the page reads them from
  the published site.
- **Reading SBML and writing Antimony:** `sbml-io` and `mc-core` from
  [sys-bio/ModelChecker](https://github.com/sys-bio/ModelChecker), pinned to a
  commit in `Cargo.toml`.

The **Antimony** and **SBML** tabs have **Save** and **Copy** buttons. **Save**
downloads what is shown as `BIOMD....ant` or `BIOMD....xml`, or
`BIOMD...-rewritten...` when rewrite options are ticked.

A model can be linked directly: `https://sys-bio.github.io/BioModelsViewer/#BIOMD0000000052`.

## Search

| Query | Finds models that... |
|---|---|
| `glycolysis yeast` | contain every word, in any field |
| `"cell cycle"` | contain the phrase |
| `52`, `BIOMD52` | are BIOMD0000000052 (first), or contain 52 |
| `author:tyson`, `a:tyson` | have a matching author |
| `journal:biophys`, `j:` | appeared in a matching journal |
| `title:...`, `name:...` | match in the publication title or model name |
| `year:2005`, `y:2000-2010`, `y:>2015` | are from that year or range |
| `-calcium` | do not contain the word |
| `insulin or glucose` | match either side of `or` |

The **No assignment rules** and **No events** checkboxes keep only models
without them; models whose SBML file cannot be read are then left out. Other
filters on the statistics are one line each (`FILTERS` in `src/app.rs`).

Case, accents, and commas or semicolons around words are ignored; words of
five letters or more tolerate a typo.

## Network

The **Network** tab draws which species changes which, as balls and sticks,
worked out by the page from the model's SBML. An arrow means the source
increases the target, a bar that it decreases it, a dashed line that one
becomes the other, and a line ending in a circle that it acts either way.
Point at a species or a connection to see what it is and the formula behind
it; click to keep it, and drag a species to move it. Type in **Find a
species** to pick out the species whose name or symbol matches (case and
punctuation are ignored, so `il6` finds IL-6), with their connections; Enter
shows the first, Escape clears. The same network is listed as tables below
the picture. It is made in `src/derive.rs`, laid out
in `src/network.rs` and drawn in `src/network_view.rs`.

- The balls are the model's species, and the variables its rate rules set.
  Constant parameters are not drawn; a parameter set by an assignment rule is
  followed through to what its rule reads.
- A reaction draws a "becomes" line from each species it uses up to each it
  makes, and a line from every other species in its rate law to what it makes
  (or, for a reaction that only removes, to what it removes).
- A rate or assignment rule draws a line from each species in its formula to
  the variable it sets.
- The sign is found by evaluating the formula at a dozen sample points around
  the model's starting values: "increases" or "decreases" when the formula
  always moves the same way, "either way" when it changes direction, and
  "affects" when no change is seen (for example, a term switched off by an
  event).
- A species' effect on itself, such as decay, is not drawn, and networks of
  more than 150 species are listed but not drawn.

The names are the model's own, and the network has not been checked against
the paper, which the page says. The same code draws the networks of the
[INFLECT Models Viewer](https://github.com/INFLECT-Praenora/inflect-models-viewer),
which also shows networks written by hand from the papers.

## Building

Needs Rust, the `wasm32-unknown-unknown` target and [Trunk](https://trunkrs.dev):

```
rustup target add wasm32-unknown-unknown
cargo install trunk
trunk serve --open        # development server with reload
trunk build --release     # into dist/
cargo test                # unit tests (native)
```

Run the page's model loading over a folder of SBML files, to catch a panic
(which would stop the page) before it ships:

```
BIOMODELS_DIR=path/to/sbml cargo test corpus -- --ignored --nocapture
```

The same for the networks (it also reads subfolders, as in BiomodelsStore,
and lists any model that takes over 100 ms):

```
BIOMODELS_DIR=path/to/sbml cargo test --release networks_corpus -- --ignored --nocapture
```

## Deployment

Pushing to `main` runs `.github/workflows/deploy.yml`, which tests, builds and
publishes to GitHub Pages. In the repository's Settings > Pages, set
**Source** to **GitHub Actions**.
