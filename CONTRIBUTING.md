# Contributing

Thanks for helping. This project is licensed under **GPL-3.0-only**; by submitting a contribution you agree it is
licensed under the same terms.

- Open an issue first for larger changes. Bug reports: Windows version, tool version, steps, expected/actual result.
- Never test serial writes on a real disk. Use the mock build (`cargo build --release --features mock-backend`, no disk
  access) or a disposable VHD(X); see `BUILDING.md`.
- Before sending a pull request run `cargo test --locked --target i686-pc-windows-msvc` (all tests must pass, no new warnings).
- Keep UI changes consistent with the existing design system in `ui/main.slint`; add strings in all three languages.
- Do not add dependencies or bundled assets without a license that is OSI-approved and GPL-3.0 compatible; list them in
  `THIRD_PARTY_NOTICES.md`.

## Review and release roles (code signing)

- **Authors**: maintainers who may push to `main`.
- **Reviewers**: every change from a non-maintainer needs a maintainer's review before merge.
- **Approvers**: each signing request is approved manually by a maintainer. Current maintainer: @robert820.
- Maintainers must use multi-factor authentication on GitHub and SignPath.
