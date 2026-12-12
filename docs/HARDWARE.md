# CPU selection and Gaussian process prediction

Use `ntk-cli hardware` to inspect the visible host and effective process parallelism. Linux uses sysfs, procfs, process affinity, Rust's available parallelism and the current cgroup v2 quota and memory files. Counts of physical cores and NUMA nodes describe the visible machine. The worker limit is the smaller of reported availability and the whole-core quota with a minimum of one. Physical memory, current free memory and administrative limits have separate fields.

Windows uses the system PowerShell inventory service when available. It queries processors, NUMA counters, video adapters, the process affinity mask and active processor-group count. WMI's AdapterRAM may truncate large cards. The mask describes the current group. Restricted installations may omit detailed counters. CPU instruction support is probed at run time. A visible display controller or a SIMD feature flag is insufficient evidence of an available numerical backend. The implemented compute paths are portable f64 and bounded Rayon CPU execution.

## Tune the actual query workload

Run `ntk-cli study --job examples/studies/tuned-gp.json --workspace lab`. A `gaussian_process` study accepts an optional `prediction` object. Choose `{"workers":2,"block":16}` for manual execution or `{"autotune":true,"workers":4,"memory_mib":128}` for a capped search. With no policy, predictions run serially in blocks of 32. The study retains query order. Each worker uses a single reusable cross-covariance vector per block. Inside an existing Rayon pool it runs serially to avoid nested pools.

The memory preflight estimates covariance, factor, worker cross vectors and output entries. It excludes allocator, basis, inputs and runtime overhead. A hard process memory limit is a separate platform feature. The dense factor still has a 512 MiB matrix guard.

The tuner samples up to 512 ordered queries, times three repetitions per worker/block pair including pool creation, and requires exact mean and standard deviation agreement with serial prediction. The lowest observed median wins. The workspace stores timings and the chosen plan in `tuning/gp-*.json`. Keys include the software version, build mode, CPU topology, SIMD, execution policy, training and query sizes, covariance family and mean class. Model coefficients and fitted factors stay in memory and never enter this cache. Hardware or model-class changes trigger a fresh search. Initial tuning can cost more than a single prediction job. Use an explicit policy for a one-off run.

## Numerical basis

For a fixed covariance `K = L Lᵀ`, form only the lower triangle. The variance term `kᵀ K⁻¹ k` equals the squared norm of the forward solve `L⁻¹ k`. The unknown-trend correction is still included. A factor update checks the new Schur complement. If it is small relative to floating-point resolution, the algorithm refits with bounded jitter. For a well-resolved append with fixed trend dimension and hyperparameters the work is quadratic. A refit costs cubic work. New hyperparameters always require a separate fit. [GP definitions](SURROGATES_1.1.md)

The performance experiment covers CPU f64. There is no claim about GPU, BLAS, mixed precision, AVX-specific code or sparse matrices. The workload is dense and profiling has to justify additional backends. Run `python3 scripts/benchmark-prediction.py PATH_TO_1_4_0_CLI PATH_TO_CURRENT_CLI` to compare startup, fitting, prediction and serialization at matched sample counts. [Validation](VALIDATION_EXTERNAL.md)
