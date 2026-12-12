"""Exercise file/SDK exports, full-domain plotting and domain errors without solver software."""
import argparse
import ctypes
import io
import csv
import json
import math
from pathlib import Path
import runpy
import subprocess
import tempfile
import xml.etree.ElementTree as ET


def verify(binary, library=None):
    binary = Path(binary).resolve()
    x = [.5, 1.5, 4., 12., 35., 62., 95.5]
    columns = {"K [s^-1]": [math.exp(t / 100) for t in x], "secondary": [2*t + 1 for t in x]}
    table = "T [eV]\tK [s^-1]\tsecondary\n" + "".join(
        f"{v}\t{columns['K [s^-1]'][i]}\t{columns['secondary'][i]}\n" for i,v in enumerate(x))
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        def run(*args, source=table, success=True):
            proc = subprocess.run([binary, "approx", "-", *args], input=source, cwd=root,
                                  text=True, capture_output=True, timeout=60)
            assert (proc.returncode == 0) == success, (args,proc.stderr)
            return proc.stdout
        report=json.loads(run("--all","--plot","--plot-file","curves.svg","--at","15.5"))
        run("--no-extrapolation", "--at", "110", success=False)
        run("--max-cv-rmse", "0", "--method", "linear", "--output", "rejected.json", success=False)
        assert not (root/"rejected.json").exists()
        run("--column", "secondary", "--max-cv-rmse", "1e-10", "--method", "linear")
        run("--max-cv-rmse", "1", source="x,y\n0,0\n1,2\n", success=False)
        assert set(report["functions"]) == set(columns) and report["x_unit"] == "eV"
        chart=ET.parse(root/"curves.svg")
        assert len(chart.findall(".//{*}polyline")) == 2
        for method in ["linear","polynomial","spline","pchip","rbf","gp","hgp","ahgp","auto"]:
            opts=["--method",method,"--samples","11","--at","-1,15.5,110"]
            c=json.loads(run(*opts))["functions"]["K [s^-1]"]
            assert c["table"][0]["x"] == x[0] and c["table"][-1]["x"] == x[-1]
            assert [v["extrapolated"] for v in c["predictions"]]==[True,False,True]
            assert c["model"]["domain"]==[x[0],x[-1]] and len(c["training"])==len(x)
            script=root/"fitted.py"
            run(*opts,"--export","python","--output",str(script))
            func=runpy.run_path(str(script))["predict"]
            for p in c["table"]+c["predictions"]:
                assert math.isclose(func("K [s^-1]",p["x"]),p["value"],rel_tol=1e-7,abs_tol=1e-7),method
        curve=json.loads(run("--method","pchip","--positive","--monotone","--log-y-axis","--plot","--plot-file","plot.html"))
        assert curve["functions"]["K [s^-1]"]["model"]["constraints"]["positive"]
        assert "<svg" in (root/"plot.html").read_text()
        assert len(list(csv.DictReader(io.StringIO(run("--export","csv","--samples","5")))))==5
        for bad in ["","x,y\n0,inf\n1,2","1,2\n1,3","x,Y,Y\n0,1,2","0,0\n1,x"]:
            run(source=bad,success=False)
        formula=run("--method","pchip","--export","formula")
        assert "t=(x-" in formula and "[0.5, 1.5]" in formula and "y=g(x)" in formula
        run("--range","12:35","--plot","--plot-file","detail.svg")
        detail=ET.parse(root/"detail.svg")
        assert len([p for p in detail.findall(".//{*}circle") if p.get("fill")=="#222"])==2
        inputs=json.dumps({"x":x,"functions":columns})
        run("--all",source=inputs)
        if library:
            module=runpy.run_path(str(Path(__file__).resolve().parents[1]/"sdk/python/ntk.py"))
            sdk=module["Toolkit"](library)
            result=sdk.approx(x,columns,method="pchip",at=[15.5])
            actual=json.loads(run("--all","--method","pchip","--at","15.5",source=inputs))
            assert result["functions"] == actual["functions"]
    print("Portable curve workflow passed")


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary")
    parser.add_argument("--library")
    args=parser.parse_args()
    verify(args.binary,args.library)
