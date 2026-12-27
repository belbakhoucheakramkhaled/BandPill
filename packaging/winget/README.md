# Winget Packaging for BandPill

This directory contains ready-to-submit Windows Package Manager (`winget`) manifests for `AkramBel.BandPill` targeting [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs).

## Validate locally on Windows

```powershell
winget validate --manifest .\packaging\winget\manifests\a\AkramBel\BandPill\1.1.0
```

You can also test installing directly from the local manifest (requires Winget local manifest install enabled):

```powershell
winget settings --enable LocalManifestFiles
winget install --manifest .\packaging\winget\manifests\a\AkramBel\BandPill\1.1.0
```

## Submit to microsoft/winget-pkgs

Option A: Submit with `wingetcreate` (recommended):

```powershell
winget install Microsoft.WingetCreate
wingetcreate submit .\packaging\winget\manifests\a\AkramBel\BandPill\1.1.0
```

Option B: Fork `microsoft/winget-pkgs`, copy `packaging/winget/manifests/a/AkramBel/BandPill/1.1.0/` into `manifests/a/AkramBel/BandPill/1.1.0/` in your fork, and open a pull request.

Once merged, users will be able to install and upgrade BandPill with:

```powershell
winget install AkramBel.BandPill
```

## Updating for future releases

When publishing a new version (for example `v1.2.0`):

1. Copy the previous version directory to the new version number.
2. Update `PackageVersion`, `RelativeFilePath`, `InstallerUrl`, `InstallerSha256`, `ReleaseDate`, and `ReleaseNotesUrl`.
3. Run `wingetcreate submit` or `wingetcreate update AkramBel.BandPill --version 1.2.0 --urls <RELEASE_ZIP_URL> --submit`.
