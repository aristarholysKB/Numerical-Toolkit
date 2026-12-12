"""Check native report integrity and cross-interface experiment reproducibility."""
import argparse
import copy
import csv
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def verify(kit, work, scientific):
    sys.path.insert(0, str(kit/"sdk/python"))
    from ntk import NtkError, Toolkit

    toolkit = Toolkit()
    cli = kit/("ntk-cli.exe" if os.name=="nt" else "ntk-cli")
    example = kit/"examples/studies/project.json"
    job = json.loads(example.read_text())
    project = job["project"]
    first = json.loads(subprocess.check_output([cli, "study", "--job", example, "--workspace", work]))["report"]
    record = first["entry"]["record"]
    assert record["complete"] and record["study"] == job["action"]["study"]
    names = {"report."+ext for ext in ["md","html","pdf","tex","csv","json"]} | {"plot.svg"}
    assert names == first["artifacts"].keys()
    directory = Path(first["directory"])
    for filename,digest in first["artifacts"].items():
        assert hashlib.sha256((directory/filename).read_bytes()).hexdigest()==digest
    assert json.loads((directory/"report.json").read_text()) == record
    assert (directory/"report.pdf").read_bytes().startswith(b"%PDF-1.4")
    if shutil.which("pdftotext"):
        text = subprocess.check_output(["pdftotext", directory/"report.pdf", "-"], text=True)
        assert record["title"] in text and "Grid response" in text
    assert "<svg" in (directory/"report.html").read_text(encoding="utf-8")
    with (directory/"report.csv").open(newline="",encoding="utf-8") as file:
        fields = {r["field"]:r["value"] for r in csv.DictReader(file)}
    key = "/result/report/selected/value"
    assert float(fields[key]) == record["result"]["report"]["selected"]["value"]

    def action(verb, **kwargs):
        return toolkit.project(project,verb,workspace=work,**kwargs)
    second=action("run",study=record["study"],title="<script>alert(1)</script>",tags=["repeat"])
    assert "<script>" not in (Path(second["directory"])/"report.html").read_text(encoding="utf-8")
    ids=[r["entry"]["id"] for r in [first,second]]
    assert len(set(ids))==2
    compared=action("compare",ids=ids,metrics=[key])["comparison"]
    values=[row["metrics"][key] for row in compared]
    assert values[0]==values[1]
    action("update",id=ids[1],archived=True,tags=["archive"])
    assert len(action("list")["runs"])==1
    assert action("list",tag="archive",include_archived=True)["runs"][0]["id"]==ids[1]
    exported=action("export",id=ids[0])["entry"]
    restored=toolkit.project("restored","import",workspace=work,entry=exported)
    assert restored["entry"]==first["entry"] and restored["artifacts"]==first["artifacts"]
    invalid=copy.deepcopy(exported)
    invalid["record"]["complete"]=False
    try:
        toolkit.project("restored","import",workspace=work,entry=invalid)
        raise AssertionError("altered record accepted")
    except NtkError:
        pass
    if scientific:
        os.environ["MPLBACKEND"]="Agg"
        os.environ["MPLCONFIGDIR"]=str(work/"mpl")
        import numpy as np
        from IPython.utils.capture import capture_output
        rows = record["result"]["report"]["levels"]
        assert len(toolkit.frame(rows))==5
        points=toolkit.coordinates(rows,"dofs","value")
        assert toolkit.spatial_index(points).query(points[2])[1]==2
        toolkit.plot(points).figure.savefig(work/"chart.png")
        with capture_output():
            toolkit.notebook_plot(first)
        integral=toolkit.study(dict(kind="integrate",method="simpson",nodes=np.array([[0,0],[1,1],[2,4]])))
        assert math.isclose(integral["report"]["report"]["integral"],8/3)
    return dict(version=record["version"],case=record["title"],evaluations_each=record["result"]["report"]["evaluations"],
                selected_values=values,absolute_difference=abs(values[0]-values[1]),reference=2/math.pi,
                absolute_error=abs(values[0]-2/math.pi),verified_artifacts=sorted(names),identical_after_import=True,
                tampering_rejected=True,scientific_extras=scientific)


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kit",type=Path,required=True)
    parser.add_argument("--scientific",action="store_true")
    parser.add_argument("--output",type=Path)
    args=parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="ntk-project-") as work:
        result=verify(args.kit.resolve(),Path(work),args.scientific)
    print(result)
    if args.output:
        args.output.parent.mkdir(exist_ok=True,parents=True)
        args.output.write_text(json.dumps(result,indent=2)+"\n")
