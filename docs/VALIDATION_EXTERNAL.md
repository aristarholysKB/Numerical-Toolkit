# External validation checklist

Record the executable and model digests, product build, OS, profile, license configuration, driver version and an independent reference value. Use copies in an isolated workspace. The following are operator checks, separate from the synthetic suite.

- [ ] COMSOL 6.4 on Windows. Use spaces, Cyrillic and UTF-8 BOM. Test study and method-call profiles. Compare each selected dataset, expression, time, sweep, unit and measured power with the graphical model. Keep the default Java security policy. Exercise allowed file exports and a denied write.
- [ ] Rebuild two valid geometries and one topology change. Check named selections, areas, volumes, centroids, adjacency, material and boundary assignments and mesh quality before solving. Confirm original MPH digest and retention on success and failure.
- [ ] On a licensed copy, verify a documented recovery procedure for the specific build and model. Compare a cold solve with a stop, confirmed save and continuation. Try an incomplete save, changed model and changed version. Measure license release after cooperative and forced stops. Never enable recovery solely from the presence of a file.
- [ ] Replay Busbar, induction and IR heater cases with independent energy balances. Clearly distinguish direct measurements, archived observations and surrogate predictions.
- [ ] Check ANSYS Mechanical and MAPDL separately, including native result selectors, license refusal, nonconvergence and termination of the complete job. Validate ElSpin and other user models against their native exports.
- [ ] Check CPU affinity, Windows processor groups, GPU memory and utilization against the platform tools. Check remote Linux, Windows and Podman process loss and recovery on authorized test hosts.

## Worker deployments

- [ ] Use a dedicated account on Linux and Windows with restricted public keys. Verify host identity independently, then run the same signed-off jobs over OpenSSH. Check denial for a missing profile, altered profile content and an unauthorized account.
- [ ] Exercise a real network interruption and loss of the controller. Confirm that completed artifacts are reused, unfinished work is rerun and no duplicate commercial license remains checked out.
- [ ] Load a reviewed core image in rootless Podman. Check its runtime CPU, memory and networking limits and compare the numerical output to a native worker.
- [ ] Verify actual GPU identifiers, VRAM and license availability on each production host. Validate the resource descriptions used by the scheduler against measured capacity.

## FEM grids

- [ ] Verify actual element orders, mesh counts, characteristic spacings, goal weights and quality against the requested mesh on each licensed solver.
- [ ] Compare the selected solution against an independent finer reference. Check nonmonotone response, stress singularities and time-error contamination.
- [ ] Establish provider support for conforming higher-dimensional splits, order elevation and any learned mesh relocation before applying them to engineering cases.

## Project workflow

- [ ] Check keyboard navigation, scaling and switching presets on Windows and Linux. Inspect high-density plots and queue recovery while the desktop is open.
- [ ] Check Unicode titles in HTML, JSON and Markdown. Review the ASCII-only PDF fallback and render the LaTeX export on the target system.

## 2.0.0 confirmation and packaging

- [ ] Extract the ZIP on a Windows x64 workstation without developer tools. Check the SHA-256, GUI, SQLite and CLI workflow with the native graphics stack. Repeat with the native MSVC package and a C ABI client. A Wine run alone does not establish native compatibility.
- [ ] Use reviewed primary and confirmation fidelity controls on one installed solver. Inspect the provider's actual mesh, tolerance and requested outputs for both levels. Verify the budget, cache identity, launched attempts and all confirmation errors against independent exports.
- [ ] Record the uncertainty coverage on independent engineering cases. Check width, residual structure and cost before accepting any automatically selected strategy.
