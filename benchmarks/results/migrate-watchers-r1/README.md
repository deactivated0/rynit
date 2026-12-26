# Timer and path migration in Artix

The guest trace covers a Unix stream echo request, a 250 ms timer and a file creation event. Both watcher services were dormant before watcher startup. The path service stayed dormant until the input appeared. Each service created its own output file. The Dinit migration suite and a separate Dinit recovery login passed. Each scenario ran once, concurrently in disposable guests. Timing comparisons are outside this run.

The test archives use the existing package revisions and include VM fault injection in the core. Use their hashes to identify this build. Reproduce with the lab deployment flags `--build-in-guest --with-extras migrate --vm-reexec-test --linked` and test kinds `systemd-migrate`, `dinit-migrate` and `dinit`.
