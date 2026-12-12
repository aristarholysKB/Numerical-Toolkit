# Reproducible experiments and reports

Run `ntk-cli study --job examples/studies/project.json --workspace lab`. The sample stores an automatic Poisson grid study in the `heat-transfer` project. Open the reported directory to read the HTML or PDF. All numerical work, rendering and checksumming run in Rust without Python or a web service.

## Keep a history

A request contains `kind: "project"`, a project name and one `action`. Project names may contain letters, digits, underscores and hyphens. The workspace holds a catalogue in `projects/project-NAME`. The study configuration, completion flag, result, profile file digest if present, NTK version, hardware inventory, time, formula and limitations form a record. Its SHA-256 ID excludes mutable tags and archive state. The outer CLI or SDK result includes the entry and an artifact digest map. Elapsed time covers the study itself. Hardware discovery and rendering are excluded.

| Action kind | Fields | Effect |
|---|---|---|
| `run` | `title`, `study`, optional `tags`, `formula`, `limitations` | Execute a study and save a new entry. External profiles follow the normal CLI or SDK rules. |
| `list` | Optional `tag`, `include_archived` | Filter recent runs, newest first. |
| `compare` | `ids` and `metrics` | Read numeric JSON pointers from two or more records. Missing values fail explicitly. |
| `update` | `id`, optional `tags` and `archived` | Replace labels, hide or restore a run. Archived data remain on disk. |
| `export` | `id` | Return a self-contained numerical entry. Save the `report.entry` field for transfer. |
| `import` | `entry` | Verify the record digest and regenerate derived reports without running the solver. An existing ID retains local labels. |

Use `--output report-envelope.json` to preserve the entire response. An exported record includes numerical results and configuration. It does not contain proprietary models, executables, local databases, the raw solver profile or externally referenced files. Preserve those inputs separately when authorized. Paths, study details and host metadata may be sensitive. Review the export before sharing. A checksum detects accidental modification. Use trusted storage and an authenticated channel to establish provenance.

## Read the artifacts

- `report.json` preserves the full numerical record. `report.csv` lists numeric and Boolean values by escaped JSON pointer.
- `report.html` and `report.md` summarize key fields. `plot.svg` holds a sampled scatter plot. `report.tex` uses a standard LaTeX picture. `report.pdf` uses the built-in Courier font with ASCII substitution for unsupported glyphs. Unicode labels are available in JSON and HTML.
- The human-readable formats show up to 24 numerical fields, 2,400 configuration characters and a sample of at most 1,000 plotted points. Inspect the complete JSON before using a result. A study without a plottable series reports that explicitly. Set `formula` and `limitations` for a custom model to replace generic guidance.

## Desktop workflow

Choose a preset under **Numerical studies**. Expand **Parameters, objectives and constraints** to edit small numeric fields and objective directions. Use JSON for large data arrays. Under **Project and reports**, enable saving, give a project and optional title and comma-separated tags. Run the study. Refresh history to reload a previous configuration. Verify the trusted external profile before rerunning. Existing manual experiments remain in SQLite.

Click a chart name to switch between available design, Pareto, sensitivity, convergence and uncertainty series. Hover over individual points to see coordinates. The display samples at most 5,000 points per series. The hardware panel shows installed resources and the current controller registry. Enter a reviewed plan path to start or resume its queue. A stop request carries the current controller ID so that a later run ignores a stale request. Closing the dashboard can leave an independently started controller running. [Queue behavior](CLUSTER.md)

## Python and notebooks

The optional helpers retain the version-one ctypes ABI. This keeps the same shared library usable from C and Python without requiring a Python-specific Rust extension or a wheel for each interpreter. PyO3 and maturin remain options if profiling demonstrates a need to avoid JSON copies.

```python
from pathlib import Path
import json
from ntk import Toolkit

ntk = Toolkit()
study = json.loads(Path("examples/studies/mesh-convergence.json").read_text())
run = ntk.project("grids", "run", workspace="lab", title="Poisson", study=study, tags=["reference"])
rows = run["entry"]["record"]["result"]["report"]["levels"]
data = ntk.frame(rows)
points = ntk.coordinates(rows, "dofs", "value")
nearest = ntk.spatial_index(points).query(points[0])
axes = ntk.plot(points, xlabel="Degrees of freedom", ylabel="Integral")
ntk.notebook_plot(run)
```

Set `PYTHONPATH` to the kit's `sdk/python` directory. The project interface uses the Python standard library. The last five lines load pandas, NumPy, SciPy, Matplotlib and IPython as needed. Only display verified local reports. `Toolkit.study` accepts arrays with a `tolist()` conversion. The numerical study runs in the native library.

## Reproduction test

The release CLI and Python SDK each evaluated five Poisson grids. Both selected the same 65-DOF integral 0.636491938067939 as the 1.8.0 reference. Export and reimport regenerated all seven files with identical digests. The altered-record check failed closed. Run `python3 scripts/validate-project.py --kit KIT --scientific` with the optional scientific packages for the [full check](../benchmarks/workflow-1.9/results.json).
