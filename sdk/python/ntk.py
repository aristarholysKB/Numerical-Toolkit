"""NTK ABI v1 bindings for Python 3.8+ using only the standard library."""
import ctypes
import json
import os
from pathlib import Path


def _array_values(value):
    """Use the array protocol without importing an optional numerical package."""
    if hasattr(value, "tolist"):
        return value.tolist()
    raise TypeError("Expected a JSON-compatible value or an array with tolist()")


class NtkError(Exception):
    """NTK returned an error with a stable machine-readable code."""

    def __init__(self, code, message):
        super().__init__(message)
        self.code = code


class Toolkit:
    def __init__(self, library=None):
        if library is None:
            filename = "ntk_sdk.dll" if os.name == "nt" else "libntk_sdk.so"
            library = Path(__file__).resolve().parents[2] / filename
        self._lib = ctypes.CDLL(str(Path(library).resolve()))
        self._lib.ntk_abi_version.argtypes = []
        self._lib.ntk_abi_version.restype = ctypes.c_uint32
        if self._lib.ntk_abi_version() != 1:
            raise RuntimeError("NTK ABI version 1 required")
        self._lib.ntk_execute_v1.argtypes = [ctypes.c_char_p, ctypes.c_size_t]
        self._lib.ntk_execute_v1.restype = ctypes.c_void_p
        self._lib.ntk_free_v1.argtypes = [ctypes.c_void_p]
        self._lib.ntk_free_v1.restype = None

    def execute(self, request):
        """Execute a versioned request and return its result or raise NtkError."""
        data = json.dumps(request, ensure_ascii=False, allow_nan=False, default=_array_values).encode("utf-8")
        ptr = self._lib.ntk_execute_v1(data, len(data))
        if not ptr:
            raise RuntimeError("NTK returned an empty pointer")
        try:
            reply = json.loads(ctypes.string_at(ptr))
        finally:
            self._lib.ntk_free_v1(ptr)
        if not reply["ok"]:
            raise NtkError(**reply["error"])
        return reply["result"]

    def study(self, job, *, workspace=None, profile=None):
        """Return the completion flag and the same numerical report as ntk-cli study."""
        request = {"version": 1, "op": "study", "job": job}
        if workspace is not None:
            request["workspace"] = os.fspath(workspace)
        if profile is not None:
            request["profile"] = os.fspath(profile)
        return self.execute(request)

    def approx(self, x, functions, **options):
        """Fit one or more named columns. Returns models, scores and sampled curves."""
        columns = {name: list(values) for name, values in functions.items()}
        if "units" not in options:
            options["units"] = {name: name[:-1].rsplit("[", 1)[1].strip()
                                for name in columns if name.endswith("]") and "[" in name}
        return self.study(dict(kind="curve_fit", x=list(x), functions=columns, **options))["report"]["report"]

    def root_start(self, method, bounds, *, options=None):
        request = {"version": 1, "op": "root_start", "method": method, "bounds": bounds}
        if options is not None:
            request["options"] = options
        return self.execute(request)

    def root_tell(self, state, x, value):
        return self.execute({"version": 1, "op": "root_tell", "state": state,
                             "x": x, "value": value})

    def workflow(self, config, *, workspace=None, profile=None):
        """Execute a unified experiment. Check report['accepted'] before using results."""
        job = dict(config)
        if job.setdefault("kind", "workflow") != "workflow":
            raise ValueError("expected a workflow")
        return self.study(job, workspace=workspace, profile=profile)["report"]["report"]

    def project(self, name, action, *, workspace, profile=None, **options):
        """Run, list, compare, update, export or import a native project record."""
        job = dict(kind="project", project=name, action=dict(kind=action, **options))
        result = self.study(job, workspace=workspace, profile=profile)
        return result["report"]["report"]

    @staticmethod
    def frame(rows):
        """Normalize records into an optional pandas DataFrame."""
        import pandas as pd
        return pd.json_normalize(rows)

    @staticmethod
    def coordinates(rows, x, y):
        """Extract two numeric report columns as a NumPy matrix."""
        import numpy as np
        return np.asarray([[row[x], row[y]] for row in rows], dtype=float).reshape(-1, 2)

    @staticmethod
    def spatial_index(points):
        """Build a SciPy nearest-neighbor index for interactive inspection."""
        from scipy.spatial import cKDTree
        return cKDTree(points)

    @staticmethod
    def plot(points, *, ax=None, xlabel="Input", ylabel="Response"):
        """Plot an NTK series on Matplotlib axes, including notebook backends."""
        import matplotlib.pyplot as plt
        if ax is None:
            _, ax = plt.subplots()
        ax.scatter(*zip(*points))
        ax.set(xlabel=xlabel, ylabel=ylabel)
        return ax

    @staticmethod
    def notebook_plot(run):
        """Display a checked local project plot in Jupyter."""
        import hashlib
        from IPython.display import SVG, display
        data = (Path(run["directory"]) / "plot.svg").read_bytes()
        if hashlib.sha256(data).hexdigest() != run["artifacts"]["plot.svg"]:
            raise ValueError("Plot digest mismatch")
        display(SVG(data=data.decode("utf-8")))
