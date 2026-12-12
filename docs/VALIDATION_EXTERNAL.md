# External validation checklist

Record the executable and model digests, product build, OS, profile, license configuration, driver version and an independent reference value. Use copies in an isolated workspace. The following are operator checks, separate from the synthetic suite.

- [ ] COMSOL 6.4 on Windows. Use spaces, Cyrillic and UTF-8 BOM. Test study and method-call profiles. Compare each selected dataset, expression, time, sweep, unit and measured power with the graphical model. Keep the default Java security policy. Exercise allowed file exports and a denied write.
- [ ] Rebuild two valid geometries and one topology change. Check named selections, areas, volumes, centroids, adjacency, material and boundary assignments and mesh quality before solving. Confirm original MPH digest and retention on success and failure.
- [ ] On a licensed copy, verify a documented recovery procedure for the specific build and model. Compare a cold solve with a stop, confirmed save and continuation. Try an incomplete save, changed model and changed version. Measure license release after cooperative and forced stops. Never enable recovery solely from the presence of a file.
- [ ] Replay Busbar, induction and IR heater cases with independent energy balances. Clearly distinguish direct measurements, archived observations and surrogate predictions.
- [ ] Check ANSYS Mechanical and MAPDL separately, including native result selectors, license refusal, nonconvergence and termination of the complete job. Validate ElSpin and other user models against their native exports.
- [ ] Check CPU affinity, Windows processor groups, GPU memory and utilization against the platform tools. Check remote Linux, Windows and Podman process loss and recovery on authorized test hosts.
