# Desktop release plan

Release currently packages macOS. The [renderer](../crates/render/src/lib.rs)
rejects other targets at compile time. The [workspace](../Cargo.toml) enables
Rune Metal and macOS media. A runner change alone cannot produce other builds.

| Target | Native work before packaging | Evidence required |
| --- | --- | --- |
| macOS | Keep Metal, VideoToolbox, Keychain and the existing signing path. | Golden render, Rune scenarios, DMG verification and ZIP license check. |
| Windows | Enable a Rune Windows backend, implement GPU rendering and hardware export, replace Unix process groups, FIFO, file identity and vault operations. | Exercise cancel, file replacement, recovery, credentials, playback and export on Windows. Test signed installer and uninstall. |
| Linux | Enable Rune Linux windowing, Vulkan rendering and a supported encoder. Implement secret storage and check desktop integration. | Exercise playback, audio sync, export and key storage on a clean Linux desktop. Test AppImage and Debian installation. |

## Rollout

1. Isolate platform services behind shared interfaces. Keep project fixtures,
   clip timing, undo and agent approval behavior identical. Keep GPL encoders disabled.
2. Run native desktop tests on each port using manual Verify. Compare decoded
   video and audio to the existing golden fixtures. Record unsupported hardware.
3. Add each passing target to Release as a parallel native packaging job.
   Use Rune win-setup and MSIX on Windows, AppImage and deb on Linux.
   Check bundled licenses, signatures where applicable and SHA-256 hashes.
4. Require every enabled platform to succeed before creating one draft.
   Test a clean install, open a project saved on another OS and export it
   before publishing. Keep branch and PR checks on Linux.
