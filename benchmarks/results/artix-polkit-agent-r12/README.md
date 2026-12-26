# Artix labwc polkit agent, r12

`rynit-artix 0.1.0-12` adds an optional `polkit-agent.service` and `labwc-desktop.target`. When `polkit-gnome` is installed, the session launcher selects that target. The agent starts after the labwc media session and remains under the user manager's supervision. Systems without the optional binary keep the existing `labwc-session.target` default.

The Artix KVM desktop test installed `polkit` and `polkit-gnome`, started the session through the launcher with both D-Bus paths, confirmed the agent's executable and active unit, and verified shutdown. The earlier desktop resource report included six managed processes, 24 threads, and 53,862 KiB combined PSS. A repeat on 2026-12-10 against `artix.polkit-agent-r39.qcow2` also passed: six processes used 18 threads and 44,622 KiB combined PSS, desktop readiness followed login by 4.1 s, and session teardown took 5 ms. The test does not trigger or interact with a polkit authentication dialog. Greeter and Xorg process startup is covered separately by [SDDM integration tests](../artix-display-manager-r7/README.md); visual output and native graphics remain unverified.

The `r34` packaged image was built from `artix.desktop-session-r32.qcow2`; `r39` is a disposable fixture-refresh child used for the final desktop check. Build and serial evidence are retained under `vm/state/`.
