"""Synthetic paired timings and live loopback acceptance checks."""
from pathlib import Path
import json
import subprocess
import sys
import tempfile
import time
import fixtures

exe = Path(sys.argv[1]).resolve()
count = 0


def run(status, *args):
    global count
    r = subprocess.run([exe, *args, "--json"], capture_output=True, text=True, timeout=30)
    assert r.returncode == status, (args, r.stdout, r.stderr)
    assert "CANARY_DO_NOT_LOG" not in r.stdout + r.stderr
    count += 1
    return json.loads(r.stdout)


with tempfile.TemporaryDirectory() as td:
    def save(name, rows):
        p = Path(td)/name
        p.write_text("".join(json.dumps(r)+"\n" for r in rows))
        return p

    def samples(gaps):
        return [dict(pair=i+1, matched=True, direct=[1,2,3,4], route=[1,2,3+x,4],
                     private="CANARY_DO_NOT_LOG") for i,x in enumerate(gaps)]

    spike = save("spike", samples([100,100,100,100,900]))
    slow = save("slow", samples([101]*4+[90]))
    assert run(0,"latency",spike)["stages"][2]["over_limit"] == 1
    report = run(1,"latency",slow)
    assert report["stages"][2]["sustained"] and len(report["findings"]) == 1
    prior = Path(td)/"previous"
    prior.write_text(json.dumps(report))
    assert run(0,"latency",slow,"--latency-baseline",prior)["stages"][2]["median_change_ms"] == 0
    run(0,"latency",slow,"--list-ms","101")
    run(1,"latency",slow,"--slow-ms","500","--list-ms","99")
    run(1,"latency",save("injected",samples([202]*5)),"--latency-baseline",slow)
    different = samples([0]*5)
    for row, x, y in zip(different,[1,2,3,100,101],[10,11,12,10,11]):
        row["direct"][0],row["route"][0] = x,y
    r = run(0,"latency",save("signed",different))
    assert r["stages"][0]["paired_delta"]["median_ms"] == 9
    for key, bad in [("matched",False),("pair",9),("route",[1,2]),("direct",[-1,2,3,4]),
                     ("route",[1,2,"invalid",4])]:
        rows = samples([0]*5)
        rows[1][key] = bad
        run(2,"latency",save("bad",rows))
    for n in [4,101]:
        run(2,"latency",save("bad",samples([1]*n)))
    run(2,"latency",slow,"--call-ms","-1")
    with fixtures.pair("normal") as (a,b):
        flags = ["compare","--direct",a,"--remote",b,"--runs","5"]
        for n in ["4","101","0"]:
            run(2,*flags[:-1],n)
        run(2,*flags,"--latency-baseline",slow)
        run(2,*flags,"--call-ms","1")
        assert len(run(0,*flags,"--slow-ms","500")["stages"]) == 3
        original = fixtures.mutate
        def delayed(case,path,method,*args):
            if method == "tools/list":
                time.sleep(.09)
            return original(case,path,method,*args)
        fixtures.mutate = delayed
        try:
            live = run(1,*flags,"--call","sample","--slow-ms","500","--list-ms","40")
            assert live["runs"] == 5 and len(live["samples"]) == 5
            assert [s["stage"] for s in live["stages"] if s["sustained"]] == ["tools/list"]
        finally:
            fixtures.mutate = original
    with fixtures.pair("missing-tool") as (a,b):
        r = run(1,"compare","--direct",a,"--remote",b,"--runs","5","--call","sample")
        assert r["stage"] == "tools/list" and r["stopped_at_run"] == 1 and "samples" not in r
print(count,"latency checks passed")
