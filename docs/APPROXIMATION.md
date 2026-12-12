# From points to a function

Extract the portable kit. The first column is the argument and each remaining column is one response. This example fits two synthetic rate coefficients across **0.5 to 95.5 eV**, prints their values at 15.5 eV, saves 1,000 values per curve and writes an offline chart. The example values illustrate file formats and units.

```sh
./ntk-cli approx examples/approx/rates.csv --all --method pchip --at 15.5 --samples 1000 --plot --plot-file rates.html --output rates.json
```

On Windows use `.\ntk-cli.exe` in the extracted directory. Open `rates.html` in a browser. The two predicted values at the given example node are **9.0e-17** and **3.1e-16 m³/s**. Symbols show observations, lines show fits, and the lower panels show held-out prediction errors. The default chart covers the complete table. Set `--range 10:50` to inspect a smaller interval. [Example table](../examples/approx/rates.csv)

## Input and constraints

To gate every export on held-out error, add `--max-cv-rmse VALUE`. The threshold applies to each chosen curve in its response unit. Missing independent validation data, including a two-point fit, fails this check. Use `--no-extrapolation` to reject out-of-domain chart limits and prediction coordinates. Both tests run before either output is written. Without these flags the original diagnostics remain available. Cross-validation measures interpolation error at held-out interior points and cannot guarantee a uniform error bound.

Acceptable inputs include comma-, semicolon- and tab-delimited text, scientific notation, UTF-8 headers, and JSON. Start with `ntk-cli approx data.csv` for the first output. Use `--all` for every response or `--column "K1 [m3/s]"` for a named response. Headerless tables use `x,y1,y2,…`. A header ending in square brackets supplies a unit label. Use `--x-unit` and `--y-unit` to override labels. Preserve a consistent unit system before fitting.

```sh
printf '0,1\n1,3\n2,5\n' | ./ntk-cli approx - --at 1.5
./ntk-cli approx examples/approx/rates.csv --all --positive --monotone --plot --log-y-axis
./ntk-cli approx examples/approx/rates.csv --export csv --output K1-table.csv
./ntk-cli approx examples/approx/rates.csv --method pchip --export formula --output K1.txt
./ntk-cli approx examples/approx/rates.csv --method gp --export python --output K1.py
```

JSON accepts `[[0,1],[1,3],[2,5]]`, `{"columns":["x","y"],"rows":[[0,1],[1,3],[2,5]]}` and `{"x":[0,1,2],"functions":{"y":[1,3,5]}}`. A verified solver export can supply the same table. Choose the independent variable and compatible study, time, sweep and units before combining results. The reader sorts the coordinates and merges identical observations at the same coordinate. Conflicting repeats, missing values, non-finite numbers and zero-length domains produce errors.

`--log-y` and `--positive` train on the logarithm and restore the response with an exponential. Both require positive observations. `--monotone` requires consistent observed ordering and limits candidates to PCHIP and linear interpolation. `--lower` and `--upper` check observations and clamp predictions to the specified physical bounds. Axis settings affect only display. A logarithmic plot requires strictly positive displayed values, including interval endpoints.

## Choosing the fit

The default `auto` compares linear interpolation, degree-at-most-two polynomial regression, natural cubic spline, PCHIP, Gaussian RBF, GP, fixed HGP and adaptive AHGP for **each** response. Interior coordinates rotate through up to four validation folds. Both endpoints stay in training to measure interpolation. Errors are measured after transforming back to physical units. The lowest RMSE wins and a numerical tie keeps the earlier candidate. With only two distinct points the automatic result is linear. Reports record the score count, MAE, RMSE, maximum absolute error, rejected candidates and the chosen method.

Dense models are compared under an explicit work budget. NTK estimates cubic work times candidate-specific fit counts. `--dense-budget` can change this limit. It is an operation estimate and elapsed time depends on hardware. If an explicitly requested method exceeds the budget, the command reports the reason. Extrapolated values carry `extrapolated: true`. Predictions beyond the observations deserve independent measurements. [Measured trade-offs](BENCHMARKS.md)

## Reusing the result

| Export | Contents |
|---|---|
| `json` | Each column's training points, unit, versioned mean model, domain, validation scores and residuals, requested values, sampled table and optional intervals |
| `csv` | Long table with function name, units, coordinate, value, extrapolation flag and optional latent bounds |
| `formula` | Piecewise expressions on explicit intervals, polynomial or RBF sums, or the evaluated GP definition with its posterior parameters |
| `python` | A standalone UTF-8 module with `predict(name, x)` and the fitted models. Uses the standard library |

For a segment `[a,b,c0,c1,c2,c3]`, set `t=(x-a)/(b-a)` and evaluate `((c3*t+c2)*t+c1)*t+c0`. Outside the domain the segment model follows the endpoint tangent. GP exports include normalized training centers, kernel parameters, dual coefficients, trend and inverse scaling. They evaluate the fitted mean without refitting. The JSON table can also contain nominal latent 95% bands. For a calibrated future-observation interval, run an `ahgp` study with separate calibration data. SVG and standalone HTML are the supported chart formats. [Uncertainty and calibration](AHGP.md)

```python
from K1 import predict
print(predict("K1 [m3/s]", 15.5))

# In the portable kit with sdk/python on the import path
from ntk import Toolkit
result = Toolkit().approx([0, 1, 2], {"force": [1, 3, 5]}, at=[1.5], units={"force": "N"})
print(result["functions"]["force"]["predictions"][0]["value"])  # 4.0
```
