//! Core Packaging Factory: emits standalone OS packages (Linux `.tar.gz` +
//! `install.sh` + optional Nix `flake.nix`/`default.nix`, Windows `.cmd`/`.ps1`
//! kit, macOS `.pkg`/`.dmg` staging), dedicated sync payload `.zip` archives,
//! and a generic sync `manifest.json` from a single [`PackagingPlan`].

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::archive::{TarGzBuilder, ZipBuilder, sha256_file_hex};
use crate::model::{
    FormatArtifact, InstallerError, InstallerManifest, ManifestFormats, ManifestPlugin,
    OsFormatMap, PluginFormat, SigningArtifact, SigningHook, TargetOs, VendorAdapter,
};

/// Options controlling optional NixOS derivation emission for Linux packages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NixPackagingOptions {
    pub enabled: bool,
    pub include_reaper_helper: bool,
    pub default_disable_dmabuf: bool,
}

impl Default for NixPackagingOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            include_reaper_helper: true,
            default_disable_dmabuf: true,
        }
    }
}

/// One prebuilt plug-in artifact directory or file fed into [`PackagingPlan`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageArtifactInput {
    pub os: TargetOs,
    pub format: PluginFormat,
    pub source_path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
}

/// Single plug-in entry inside a [`PackagingPlan`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackagePluginSpec {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub tagline: String,
    #[serde(default)]
    pub preview_url: String,
    #[serde(default)]
    pub dev_notes: String,
    pub plugin_version: String,
    #[serde(default)]
    pub rev: String,
    pub artifacts: Vec<PackageArtifactInput>,
}

/// Declarative single-source-of-truth packaging plan consumed by [`PackagingFactory`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackagingPlan {
    pub release_id: String,
    pub shell_version: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub hub_origin: String,
    pub plugins: Vec<PackagePluginSpec>,
    #[serde(default)]
    pub nix: NixPackagingOptions,
}

/// Concrete paths emitted by [`PackagingFactory::emit`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackagingOutputs {
    pub manifest_path: PathBuf,
    pub sync_zips: Vec<PathBuf>,
    pub linux_tarballs: Vec<PathBuf>,
    pub nix_flake_path: Option<PathBuf>,
    pub nix_default_path: Option<PathBuf>,
    pub windows_kits: Vec<PathBuf>,
    pub macos_staging_dirs: Vec<PathBuf>,
    pub signed_artifacts: Vec<PathBuf>,
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Emits standalone OS installers, sync payload ZIPs, and sync manifests from
/// one [`PackagingPlan`].
pub struct PackagingFactory<'a> {
    vendor: &'a dyn VendorAdapter,
    signer: &'a dyn SigningHook,
}

impl<'a> PackagingFactory<'a> {
    pub fn new(vendor: &'a dyn VendorAdapter, signer: &'a dyn SigningHook) -> Self {
        Self { vendor, signer }
    }

    pub fn emit(
        &self,
        plan: &PackagingPlan,
        output_dir: &Path,
    ) -> Result<PackagingOutputs, InstallerError> {
        if plan.release_id.trim().is_empty() {
            return Err(InstallerError::InvalidInput(
                "packaging plan release_id cannot be empty".into(),
            ));
        }
        if plan.plugins.is_empty() {
            return Err(InstallerError::InvalidInput(
                "packaging plan must include at least one plugin".into(),
            ));
        }

        fs::create_dir_all(output_dir)?;
        let mut outputs = PackagingOutputs::default();
        let mut manifest_plugins = Vec::with_capacity(plan.plugins.len());
        let mut has_linux_artifacts = false;

        for plugin in &plan.plugins {
            let mut by_os: BTreeMap<String, OsFormatMap> = BTreeMap::new();

            for art in &plugin.artifacts {
                let src_meta = fs::symlink_metadata(&art.source_path).map_err(|_| {
                    InstallerError::InvalidInput(format!(
                        "artifact source path does not exist: {}",
                        art.source_path.display()
                    ))
                })?;
                if src_meta.file_type().is_symlink() {
                    return Err(InstallerError::Archive(format!(
                        "refusing to package symlink source: {}",
                        art.source_path.display()
                    )));
                }

                // Stage a clean, symlink-free copy before signing and archiving.
                let work_dir = output_dir.join(format!(
                    ".manifold-pkg-work-{}-{}-{}-{}",
                    plugin.slug,
                    art.os.as_str(),
                    art.format.as_str(),
                    unique_stamp()
                ));
                fs::create_dir_all(&work_dir)?;
                let _work_guard = TempDirGuard(work_dir.clone());
                copy_artifact_into(&art.source_path, &work_dir)?;

                // Sign real platform executable payloads / bundles before archiving.
                match art.os {
                    TargetOs::Windows => {
                        let targets = collect_windows_signing_targets(&work_dir)?;
                        for target in targets {
                            self.signer.sign(&SigningArtifact {
                                os: TargetOs::Windows,
                                kind: "windows-pe".to_owned(),
                                path: target.clone(),
                            })?;
                            outputs.signed_artifacts.push(target);
                        }
                    }
                    TargetOs::Macos => {
                        let targets = collect_macos_signing_targets(&work_dir)?;
                        for target in targets {
                            self.signer.sign(&SigningArtifact {
                                os: TargetOs::Macos,
                                kind: "macos-bundle".to_owned(),
                                path: target.clone(),
                            })?;
                            outputs.signed_artifacts.push(target);
                        }
                    }
                    TargetOs::Linux => {}
                }

                // Emit standalone OS installer kit from the signed stage.
                match art.os {
                    TargetOs::Linux => {
                        has_linux_artifacts = true;
                        let tar_path =
                            self.emit_linux_tarball(plan, plugin, art, &work_dir, output_dir)?;
                        self.signer.sign(&SigningArtifact {
                            os: TargetOs::Linux,
                            kind: "linux-tarball".to_owned(),
                            path: tar_path.clone(),
                        })?;
                        outputs.signed_artifacts.push(tar_path.clone());
                        outputs.linux_tarballs.push(tar_path);
                    }
                    TargetOs::Windows => {
                        let kit_dir =
                            self.emit_windows_kit(plan, plugin, art, &work_dir, output_dir)?;
                        outputs.windows_kits.push(kit_dir);
                    }
                    TargetOs::Macos => {
                        let stage_dir =
                            self.emit_macos_staging(plan, plugin, art, &work_dir, output_dir)?;
                        outputs.macos_staging_dirs.push(stage_dir);
                    }
                }

                // Emit a dedicated sync payload ZIP directly installable by DefaultInstallerEngine
                // and derive manifest filename, size, and SHA-256 from this exact ZIP.
                let sync_zip = self.emit_sync_zip(plugin, art, &work_dir, output_dir)?;
                let sha256 = sha256_file_hex(&sync_zip)?;
                let size_bytes = fs::metadata(&sync_zip)?.len();
                let filename = art.filename.clone().unwrap_or_else(|| {
                    sync_zip
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("payload.zip")
                        .to_owned()
                });
                outputs.sync_zips.push(sync_zip);

                let download_url = art.download_url.clone().unwrap_or_else(|| {
                    if plan.hub_origin.is_empty() {
                        format!(
                            "/api/v1/installer/download/{}/{}/{}",
                            plugin.slug,
                            art.os.as_str(),
                            art.format.as_str()
                        )
                    } else {
                        format!(
                            "{}/api/v1/installer/download/{}/{}/{}",
                            plan.hub_origin.trim_end_matches('/'),
                            plugin.slug,
                            art.os.as_str(),
                            art.format.as_str()
                        )
                    }
                });

                let entry = by_os.entry(art.os.as_str().to_owned()).or_default();
                let formatted = FormatArtifact {
                    filename,
                    download_url,
                    size_bytes,
                    raw_sha256: sha256,
                    provisioned: false,
                };
                match art.format {
                    PluginFormat::Vst3 => entry.vst3 = Some(formatted),
                    PluginFormat::Clap => entry.clap = Some(formatted),
                }
            }

            manifest_plugins.push(ManifestPlugin {
                slug: plugin.slug.clone(),
                name: plugin.name.clone(),
                group: plugin.group.clone(),
                category: plugin.category.clone(),
                tagline: plugin.tagline.clone(),
                preview_url: plugin.preview_url.clone(),
                dev_notes: plugin.dev_notes.clone(),
                plugin_version: plugin.plugin_version.clone(),
                rev: plugin.rev.clone(),
                badge: format!("v{}", plugin.plugin_version),
                formats: ManifestFormats::ByOs(by_os),
            });
        }

        if has_linux_artifacts && plan.nix.enabled {
            let nix_dir = output_dir.join("nix");
            fs::create_dir_all(&nix_dir)?;
            let flake_path = nix_dir.join("flake.nix");
            let default_path = nix_dir.join("default.nix");
            fs::write(&flake_path, self.render_nix_flake(plan))?;
            fs::write(&default_path, self.render_nix_default(plan))?;
            outputs.nix_flake_path = Some(flake_path);
            outputs.nix_default_path = Some(default_path);
        }

        let hub_origin = if plan.hub_origin.is_empty() {
            self.vendor
                .default_hub_origin()
                .unwrap_or_default()
                .to_owned()
        } else {
            plan.hub_origin.clone()
        };

        let manifest = InstallerManifest {
            schema_version: 1,
            hub_origin,
            release_id: plan.release_id.clone(),
            shell_version: plan.shell_version.clone(),
            published_at: plan.published_at.clone(),
            os: "all".to_owned(),
            plugins: manifest_plugins,
            ..InstallerManifest::default()
        };

        let manifest_path = output_dir.join("manifest.json");
        let json = serde_json::to_string_pretty(&manifest)
            .map_err(|e| InstallerError::Io(format!("manifest serialize error: {e}")))?;
        fs::write(&manifest_path, json)?;
        outputs.manifest_path = manifest_path;

        Ok(outputs)
    }

    fn emit_sync_zip(
        &self,
        plugin: &PackagePluginSpec,
        art: &PackageArtifactInput,
        staged_root: &Path,
        output_dir: &Path,
    ) -> Result<PathBuf, InstallerError> {
        let sync_dir = output_dir.join("sync");
        fs::create_dir_all(&sync_dir)?;
        let default_name = format!(
            "{}-{}-{}-{}.zip",
            plugin.slug,
            plugin.plugin_version,
            art.os.as_str(),
            art.format.as_str()
        );
        let filename = art
            .filename
            .as_deref()
            .filter(|f| f.ends_with(".zip") && !f.contains('/') && !f.contains('\\'))
            .unwrap_or(&default_name);
        let zip_path = sync_dir.join(filename);
        let mut zip = ZipBuilder::default();
        append_dir_to_zip(&mut zip, staged_root, "")?;
        let bytes = zip.finish()?;
        let tmp = sync_dir.join(format!(".{filename}.tmp.{}", unique_stamp()));
        fs::write(&tmp, bytes)?;
        replace_file_atomic(&tmp, &zip_path)?;
        Ok(zip_path)
    }

    fn emit_linux_tarball(
        &self,
        plan: &PackagingPlan,
        plugin: &PackagePluginSpec,
        art: &PackageArtifactInput,
        staged_root: &Path,
        output_dir: &Path,
    ) -> Result<PathBuf, InstallerError> {
        let linux_dir = output_dir.join("linux");
        fs::create_dir_all(&linux_dir)?;
        let stem = format!(
            "{}-{}-linux-x64-{}",
            plugin.slug,
            plugin.plugin_version,
            art.format.as_str()
        );
        let tar_path = linux_dir.join(format!("{stem}.tar.gz"));
        let tmp_tar = linux_dir.join(format!(".{stem}.tar.gz.tmp.{}", unique_stamp()));
        let file = File::create(&tmp_tar)?;
        let mut tar = TarGzBuilder::new(file);

        let install_sh = render_linux_install_sh(art.format);
        let install_txt = self.render_linux_install_txt(plan, plugin, art.format);
        tar.append_file(&format!("{stem}/install.sh"), 0o755, install_sh.as_bytes())?;
        tar.append_file(
            &format!("{stem}/INSTALL.txt"),
            0o644,
            install_txt.as_bytes(),
        )?;

        append_dir_recursive(&mut tar, staged_root, &stem)?;
        tar.finish()?;
        replace_file_atomic(&tmp_tar, &tar_path)?;
        Ok(tar_path)
    }

    fn emit_windows_kit(
        &self,
        plan: &PackagingPlan,
        plugin: &PackagePluginSpec,
        art: &PackageArtifactInput,
        staged_root: &Path,
        output_dir: &Path,
    ) -> Result<PathBuf, InstallerError> {
        let win_root = output_dir.join("windows");
        fs::create_dir_all(&win_root)?;
        let kit_name = format!("{}-{}", plugin.slug, art.format.as_str());
        let kit_dir = win_root.join(&kit_name);
        let tmp_dir = win_root.join(format!(".{kit_name}.tmp.{}", unique_stamp()));
        fs::create_dir_all(&tmp_dir)?;
        let _tmp_guard = TempDirGuard(tmp_dir.clone());

        let fmt_upper = art.format.upper();
        let cmd_name = format!("Install-{fmt_upper}.cmd");
        let ps1_name = format!("Install-{fmt_upper}.ps1");

        fs::write(tmp_dir.join(&cmd_name), render_windows_cmd(art.format))?;
        fs::write(
            tmp_dir.join(&ps1_name),
            render_windows_ps1(art.format, self.vendor.vendor_name()),
        )?;
        fs::write(
            tmp_dir.join("INSTALL.txt"),
            self.render_windows_install_txt(plan, plugin, art.format),
        )?;

        copy_dir_recursive(staged_root, &tmp_dir)?;

        let descriptor = serde_json::json!({
            "schemaVersion": 1,
            "vendor": self.vendor.vendor_name(),
            "productLine": self.vendor.product_line(),
            "plugin": plugin.name,
            "slug": plugin.slug,
            "version": plugin.plugin_version,
            "shellVersion": plan.shell_version,
            "format": art.format.as_str(),
            "installerEntrypoint": cmd_name,
            "powershellScript": ps1_name,
        });
        fs::write(
            tmp_dir.join("windows-installer.json"),
            serde_json::to_string_pretty(&descriptor).unwrap_or_default(),
        )?;

        replace_dir_atomic(&tmp_dir, &kit_dir)?;
        Ok(kit_dir)
    }

    fn emit_macos_staging(
        &self,
        plan: &PackagingPlan,
        plugin: &PackagePluginSpec,
        art: &PackageArtifactInput,
        staged_root: &Path,
        output_dir: &Path,
    ) -> Result<PathBuf, InstallerError> {
        let mac_root = output_dir.join("macos");
        fs::create_dir_all(&mac_root)?;
        let stage_name = format!("{}-{}", plugin.slug, art.format.as_str());
        let stage_dir = mac_root.join(&stage_name);
        let tmp_dir = mac_root.join(format!(".{stage_name}.tmp.{}", unique_stamp()));
        let payload_root = tmp_dir.join("root");
        fs::create_dir_all(&payload_root)?;
        let _tmp_guard = TempDirGuard(tmp_dir.clone());

        copy_dir_recursive(staged_root, &payload_root)?;

        let install_location = match art.format {
            PluginFormat::Vst3 => "/Library/Audio/Plug-Ins/VST3",
            PluginFormat::Clap => "/Library/Audio/Plug-Ins/CLAP",
        };
        let identifier = format!(
            "{}.{}.{}",
            self.vendor.bundle_identifier_prefix(),
            plugin.slug,
            art.format.as_str()
        );
        let default_pkg_name = format!(
            "{}-{}-{}.pkg",
            sanitize_filename_token(&plugin.slug),
            sanitize_filename_token(&plugin.plugin_version),
            art.format.as_str()
        );
        let default_dmg_name = format!(
            "{}-{}-{}.dmg",
            sanitize_filename_token(&plugin.slug),
            sanitize_filename_token(&plugin.plugin_version),
            art.format.as_str()
        );
        let pkg_script = format!(
            "#!/usr/bin/env bash\n\
             set -euo pipefail\n\
             DIR=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n\
             DEFAULT_NAME={default_pkg}\n\
             OUT=\"${{1:-$DIR/$DEFAULT_NAME}}\"\n\
             pkgbuild --root \"$DIR/root\" --identifier {identifier} --version {ver} --install-location {install_loc} -- \"$OUT\"\n\
             printf 'Built %s\\n' \"$OUT\"\n",
            default_pkg = shell_single_quote(&default_pkg_name),
            identifier = shell_single_quote(&identifier),
            ver = shell_single_quote(&plugin.plugin_version),
            install_loc = shell_single_quote(install_location),
        );
        let dmg_script = format!(
            "#!/usr/bin/env bash\n\
             set -euo pipefail\n\
             DIR=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n\
             DEFAULT_NAME={default_dmg}\n\
             OUT=\"${{1:-$DIR/$DEFAULT_NAME}}\"\n\
             hdiutil create -volname {volname} -srcfolder \"$DIR/root\" -ov -format UDZO \"$OUT\"\n\
             printf 'Built %s\\n' \"$OUT\"\n",
            default_dmg = shell_single_quote(&default_dmg_name),
            volname = shell_single_quote(&plugin.name),
        );
        let install_txt = format!(
            "{product} - {name} ({fmt} | macOS)\nVendor: {vendor} | Shell: v{shell}\n\nInstall into ~/Library/Audio/Plug-Ins/{fmt} or run ./build-pkg.sh for system-wide .pkg deployment.\n",
            product = self.vendor.product_line(),
            name = plugin.name,
            fmt = art.format.upper(),
            vendor = self.vendor.vendor_name(),
            shell = plan.shell_version,
        );

        let pkg_path = tmp_dir.join("build-pkg.sh");
        let dmg_path = tmp_dir.join("build-dmg.sh");
        fs::write(&pkg_path, pkg_script)?;
        fs::write(&dmg_path, dmg_script)?;
        fs::write(tmp_dir.join("INSTALL.txt"), install_txt)?;
        set_executable(&pkg_path)?;
        set_executable(&dmg_path)?;

        replace_dir_atomic(&tmp_dir, &stage_dir)?;
        Ok(stage_dir)
    }

    fn render_linux_install_txt(
        &self,
        plan: &PackagingPlan,
        plugin: &PackagePluginSpec,
        format: PluginFormat,
    ) -> String {
        let dest = match format {
            PluginFormat::Vst3 => "~/.vst3",
            PluginFormat::Clap => "~/.clap",
        };
        let support = self
            .vendor
            .support_url()
            .map(|u| format!("Support: {u}\n"))
            .unwrap_or_default();
        format!(
            "{product} - {name} ({fmt} | Linux x64)\n\
             Vendor: {vendor} | Engine Shell: v{shell}\n\
             {support}========================================================================\n\n\
             INSTALL:\n\
               Run ./install.sh (installs into {dest}) and rescan plug-ins in your DAW.\n\n\
             WEBVIEW UI RUNTIME (Linux):\n\
               WebKitGTK 4.1 + GTK3 + libsoup3 + glib:\n\
                 - Arch / Omarchy : webkit2gtk-4.1 gtk3 libsoup3 glib2\n\
                 - Debian / Ubuntu: libwebkit2gtk-4.1-0 libgtk-3-0 libsoup-3.0-0\n\
                 - Fedora         : webkit2gtk4.1 gtk3 libsoup3\n\
               Manifold automatically sets WEBKIT_DISABLE_DMABUF_RENDERER=1 under XWayland\n\
               (override with WEBKIT_DISABLE_DMABUF_RENDERER=0 if desired).\n\n\
             NIXOS:\n\
               See the generated nix/flake.nix and nix/default.nix — bundles webkitgtk_4_1,\n\
               gtk3, libsoup_3, and glib with an overridable WEBKIT_DISABLE_DMABUF_RENDERER\n\
               default so NixOS users do not need to manually wrap REAPER.\n",
            product = self.vendor.product_line(),
            name = plugin.name,
            fmt = format.upper(),
            vendor = self.vendor.vendor_name(),
            shell = plan.shell_version,
        )
    }

    fn render_windows_install_txt(
        &self,
        plan: &PackagingPlan,
        plugin: &PackagePluginSpec,
        format: PluginFormat,
    ) -> String {
        let dest = match format {
            PluginFormat::Vst3 => r"C:\Program Files\Common Files\VST3",
            PluginFormat::Clap => r"C:\Program Files\Common Files\CLAP",
        };
        let cmd_name = format!("Install-{}.cmd", format.upper());
        [
            format!(
                "{} - {} ({} | Windows x64)",
                sanitize_ascii_line(self.vendor.product_line()),
                sanitize_ascii_line(&plugin.name),
                format.upper()
            ),
            format!(
                "Vendor: {} | Engine Shell: v{}",
                sanitize_ascii_line(self.vendor.vendor_name()),
                sanitize_ascii_line(&plan.shell_version)
            ),
            "========================================================================".to_owned(),
            String::new(),
            "FAST INSTALL:".to_owned(),
            "  1. Extract the full archive to a normal folder first.".to_owned(),
            format!("  2. Double-click \"{cmd_name}\" and approve the Administrator prompt."),
            format!("  3. Rescan {} plug-ins in your DAW.", format.upper()),
            String::new(),
            "MANUAL INSTALL:".to_owned(),
            format!("  Copy the plug-in bundle into {dest} and rescan in your DAW."),
            String::new(),
        ]
        .join("\r\n")
    }

    fn render_nix_flake(&self, plan: &PackagingPlan) -> String {
        let dmabuf_default = if plan.nix.default_disable_dmabuf {
            "1"
        } else {
            "0"
        };
        let reaper_let = if plan.nix.include_reaper_helper {
            "      reaperPackages = with pkgs; [ pipewire.jack webkitgtk_4_1 gtk3 libsoup_3 glib ];\n"
        } else {
            ""
        };
        let reaper_pkg = if plan.nix.include_reaper_helper {
            "        # Wrapped REAPER helper with WebKitGTK runtime + overridable XWayland DMABUF guard\n\
             \x20       reaper-wrapped = pkgs.symlinkJoin {\n\
             \x20         name = \"reaper-manifold-wrapped\";\n\
             \x20         nativeBuildInputs = [ pkgs.makeWrapper ];\n\
             \x20         paths = [ pkgs.reaper ];\n\
             \x20         postBuild = ''\n\
             \x20           wrapProgram \"$out/bin/reaper\" \\\n\
             \x20             --prefix LD_LIBRARY_PATH : \"${pkgs.lib.makeLibraryPath reaperPackages}\" \\\n\
             \x20             --run 'export WEBKIT_DISABLE_DMABUF_RENDERER=\"''${WEBKIT_DISABLE_DMABUF_RENDERER:-${defaultDisableDmabuf}}\"'\n\
             \x20         '';\n\
             \x20       };\n"
        } else {
            ""
        };

        let desc = escape_nix_string(&format!(
            "{} {} (Manifold shell v{}) - Linux & NixOS bundle",
            self.vendor.vendor_name(),
            self.vendor.product_line(),
            plan.shell_version
        ));

        format!(
            "{{\n\
               description = \"{desc}\";\n\
               inputs.nixpkgs.url = \"github:NixOS/nixpkgs/nixos-unstable\";\n\
               outputs = {{ self, nixpkgs }}:\n\
                 let\n\
                   system = \"x86_64-linux\";\n\
                   pkgs = import nixpkgs {{ inherit system; }};\n\
                   runtimeLibs = with pkgs; [ webkitgtk_4_1 gtk3 libsoup_3 glib ];\n\
                   defaultDisableDmabuf = \"{dmabuf_default}\";\n\
             {reaper_let}    in {{\n\
                   packages.${{system}} = {{\n\
                     default = pkgs.callPackage ./default.nix {{ inherit runtimeLibs defaultDisableDmabuf; }};\n\
             {reaper_pkg}      }};\n\
                 }};\n\
             }}\n"
        )
    }

    fn render_nix_default(&self, plan: &PackagingPlan) -> String {
        let dmabuf_default = if plan.nix.default_disable_dmabuf {
            "1"
        } else {
            "0"
        };
        let desc = escape_nix_string(&format!(
            "{} {} plug-in distribution with bundled WebKitGTK runtime",
            self.vendor.vendor_name(),
            self.vendor.product_line()
        ));
        let shell = escape_nix_string(&plan.shell_version);
        format!(
            "{{ pkgs ? import <nixpkgs> {{}}\n\
             , lib ? pkgs.lib\n\
             , runtimeLibs ? with pkgs; [ webkitgtk_4_1 gtk3 libsoup_3 glib ]\n\
             , defaultDisableDmabuf ? \"{dmabuf_default}\"\n\
             }}:\n\
             pkgs.stdenvNoCC.mkDerivation {{\n\
               pname = \"manifold-plugins-{rel}\";\n\
               version = \"{shell}\";\n\
               src = ../linux;\n\
               nativeBuildInputs = [ pkgs.makeWrapper ];\n\
               dontBuild = true;\n\
               installPhase = ''\n\
                 mkdir -p \"$out/share/manifold/linux\" \"$out/bin\"\n\
                 cp -a . \"$out/share/manifold/linux/\"\n\
                 cat > \"$out/bin/manifold-runtime-env\" <<'EOF'\n\
                 #!/usr/bin/env bash\n\
                 export LD_LIBRARY_PATH=\"''${{LD_LIBRARY_PATH:+$LD_LIBRARY_PATH:}}${{lib.makeLibraryPath runtimeLibs}}\"\n\
                 export WEBKIT_DISABLE_DMABUF_RENDERER=\"''${{WEBKIT_DISABLE_DMABUF_RENDERER:-${{defaultDisableDmabuf}}}}\"\n\
                 exec \"$@\"\n\
                 EOF\n\
                 chmod +x \"$out/bin/manifold-runtime-env\"\n\
               '';\n\
               meta = with lib; {{\n\
                 description = \"{desc}\";\n\
                 platforms = [ \"x86_64-linux\" ];\n\
               }};\n\
             }}\n",
            rel = sanitize_nix_ident(&plan.release_id),
        )
    }
}

fn sanitize_nix_ident(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

fn sanitize_filename_token(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

fn escape_nix_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '$' if chars.peek() == Some(&'{') => {
                out.push_str("\\$");
            }
            other => out.push(other),
        }
    }
    out
}

fn shell_single_quote(raw: &str) -> String {
    let escaped = raw.replace('\'', "'\"'\"'");
    format!("'{escaped}'")
}

fn sanitize_ascii_line(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii() && *c != '\r' && *c != '\n')
        .collect()
}

fn escape_ps_single_quote(raw: &str) -> String {
    sanitize_ascii_line(raw).replace('\'', "''")
}

fn render_linux_install_sh(format: PluginFormat) -> String {
    match format {
        PluginFormat::Vst3 => [
            "#!/usr/bin/env bash",
            "set -euo pipefail",
            "SRC=\"$(cd \"$(dirname \"$0\")\" && pwd)\"",
            "DEST=\"$HOME/.vst3\"",
            "mkdir -p \"$DEST\"",
            "for b in \"$SRC\"/*.vst3; do",
            "  [ -d \"$b\" ] || continue",
            "  rm -rf \"$DEST/$(basename \"$b\")\"",
            "  cp -a \"$b\" \"$DEST/\"",
            "  echo \"Installed $(basename \"$b\") -> $DEST\"",
            "done",
            "",
        ]
        .join("\n"),
        PluginFormat::Clap => [
            "#!/usr/bin/env bash",
            "set -euo pipefail",
            "SRC=\"$(cd \"$(dirname \"$0\")\" && pwd)\"",
            "DEST=\"$HOME/.clap\"",
            "mkdir -p \"$DEST\"",
            "for f in \"$SRC\"/*.clap; do",
            "  [ -e \"$f\" ] || continue",
            "  rm -rf \"$DEST/$(basename \"$f\")\"",
            "  cp -a \"$f\" \"$DEST/\"",
            "  echo \"Installed $(basename \"$f\") -> $DEST\"",
            "done",
            "[ -f \"$SRC/manifold-editor\" ] && cp -a \"$SRC/manifold-editor\" \"$DEST/\"",
            "if [ -d \"$SRC/assets\" ]; then",
            "  mkdir -p \"$DEST/assets\"",
            "  cp -a \"$SRC/assets/.\" \"$DEST/assets/\"",
            "fi",
            "",
        ]
        .join("\n"),
    }
}

fn render_windows_cmd(format: PluginFormat) -> String {
    let fmt_upper = format.upper();
    let ps1 = format!("Install-{fmt_upper}.ps1");
    [
        "@echo off",
        "setlocal",
        &format!("title Manifold {fmt_upper} Installer"),
        &format!("if not exist \"%~dp0{ps1}\" ("),
        &format!("  echo [ERROR] Could not find {ps1}. Extract the full archive first."),
        "  pause",
        "  exit /b 1",
        ")",
        &format!("powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"%~dp0{ps1}\""),
        "set \"RC=%ERRORLEVEL%\"",
        "if not \"%RC%\"==\"0\" pause",
        "exit /b %RC%",
        "",
    ]
    .join("\r\n")
}

fn render_windows_ps1(format: PluginFormat, vendor: &str) -> String {
    let dest = match format {
        PluginFormat::Vst3 => r"C:\Program Files\Common Files\VST3",
        PluginFormat::Clap => r"C:\Program Files\Common Files\CLAP",
    };
    let safe_vendor = escape_ps_single_quote(vendor);
    let copy_step = match format {
        PluginFormat::Vst3 => {
            "Get-ChildItem -LiteralPath $SourceDir -Filter '*.vst3' -Directory | ForEach-Object {\r\n\
             \x20 $target = Join-Path $dest $_.Name\r\n\
             \x20 if (Test-Path -LiteralPath $target) { Remove-Item -LiteralPath $target -Recurse -Force }\r\n\
             \x20 Copy-Item -LiteralPath $_.FullName -Destination $target -Recurse -Force\r\n\
             \x20 Write-Host \"Installed $($_.Name) -> $dest\"\r\n\
             }"
        }
        PluginFormat::Clap => {
            "Get-ChildItem -LiteralPath $SourceDir -Filter '*.clap' -File | ForEach-Object {\r\n\
             \x20 Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $dest $_.Name) -Force\r\n\
             \x20 Write-Host \"Installed $($_.Name) -> $dest\"\r\n\
             }\r\n\
             foreach ($helper in @('manifold-editor.exe', 'WebView2Loader.dll')) {\r\n\
             \x20 $srcHelper = Join-Path $SourceDir $helper\r\n\
             \x20 if (Test-Path -LiteralPath $srcHelper -PathType Leaf) {\r\n\
             \x20   Copy-Item -LiteralPath $srcHelper -Destination (Join-Path $dest $helper) -Force\r\n\
             \x20 }\r\n\
             }\r\n\
             $assets = Join-Path $SourceDir 'assets'\r\n\
             if (Test-Path -LiteralPath $assets -PathType Container) {\r\n\
             \x20 $dstAssets = Join-Path $dest 'assets'\r\n\
             \x20 New-Item -ItemType Directory -Path $dstAssets -Force | Out-Null\r\n\
             \x20 Get-ChildItem -LiteralPath $assets -Recurse -File | ForEach-Object {\r\n\
             \x20   $rel = $_.FullName.Substring($assets.Length).TrimStart('\\', '/')\r\n\
             \x20   $outFile = Join-Path $dstAssets $rel\r\n\
             \x20   $outDir = Split-Path -Parent $outFile\r\n\
             \x20   if (-not (Test-Path -LiteralPath $outDir)) { New-Item -ItemType Directory -Path $outDir -Force | Out-Null }\r\n\
             \x20   Copy-Item -LiteralPath $_.FullName -Destination $outFile -Force\r\n\
             \x20 }\r\n\
             }"
        }
    };
    [
        "param([string]$SourceDir = '')",
        "$ErrorActionPreference = 'Stop'",
        &format!("$dest = '{dest}'"),
        "if ([string]::IsNullOrWhiteSpace($SourceDir)) { $SourceDir = Split-Path -Parent $PSCommandPath }",
        "$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)",
        "if (-not $isAdmin) {",
        "  $cmd = \"& '$($PSCommandPath -replace \"'\",\"''\")' -SourceDir '$($SourceDir -replace \"'\",\"''\")'\"",
        "  $enc = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($cmd))",
        "  $proc = Start-Process powershell.exe -Verb RunAs -PassThru -Wait -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-EncodedCommand',$enc)",
        "  exit $proc.ExitCode",
        "}",
        "New-Item -ItemType Directory -Path $dest -Force | Out-Null",
        &format!("Write-Host ('Installing ' + '{safe_vendor}' + ' plug-ins into ' + $dest)"),
        copy_step,
        "",
    ]
    .join("\r\n")
}

fn collect_windows_signing_targets(dir: &Path) -> Result<Vec<PathBuf>, InstallerError> {
    let mut out = Vec::new();
    collect_windows_signing_targets_rec(dir, &mut out)?;
    out.sort();
    Ok(out)
}

fn collect_windows_signing_targets_rec(
    dir: &Path,
    out: &mut Vec<PathBuf>,
) -> Result<(), InstallerError> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            return Err(InstallerError::Archive(format!(
                "unexpected symlink in staging dir: {}",
                path.display()
            )));
        }
        if meta.is_dir() {
            collect_windows_signing_targets_rec(&path, out)?;
        } else if meta.is_file() {
            let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if lower.ends_with(".vst3")
                || lower.ends_with(".clap")
                || lower.ends_with(".dll")
                || lower.ends_with(".exe")
            {
                out.push(path);
            }
        }
    }
    Ok(())
}

fn collect_macos_signing_targets(dir: &Path) -> Result<Vec<PathBuf>, InstallerError> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if (meta.is_dir() || meta.is_file())
            && (lower.ends_with(".vst3") || lower.ends_with(".clap") || lower == "manifold-editor")
        {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

fn append_dir_to_zip(zip: &mut ZipBuilder, dir: &Path, prefix: &str) -> Result<(), InstallerError> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            return Err(InstallerError::Archive(format!(
                "refusing to archive symlink `{}`",
                path.display()
            )));
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let member = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if meta.is_dir() {
            append_dir_to_zip(zip, &path, &member)?;
        } else if meta.is_file() {
            let data = fs::read(&path)?;
            let mode = file_posix_mode(&path);
            zip.add_file(member, mode, data);
        }
    }
    Ok(())
}

fn append_dir_recursive<W: std::io::Write>(
    tar: &mut TarGzBuilder<W>,
    dir: &Path,
    prefix: &str,
) -> Result<(), InstallerError> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            return Err(InstallerError::Archive(format!(
                "refusing to package symlink `{}`",
                path.display()
            )));
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let member = format!("{prefix}/{name}");
        if meta.is_dir() {
            append_dir_recursive(tar, &path, &member)?;
        } else if meta.is_file() {
            let data = fs::read(&path)?;
            let mode = file_posix_mode(&path);
            tar.append_file(&member, mode, &data)?;
        }
    }
    Ok(())
}

fn copy_artifact_into(src: &Path, dest_dir: &Path) -> Result<(), InstallerError> {
    let meta = fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        return Err(InstallerError::Archive(format!(
            "refusing to copy symlink source `{}`",
            src.display()
        )));
    }
    if meta.is_file() {
        let name = src
            .file_name()
            .ok_or_else(|| InstallerError::InvalidInput("artifact missing file name".into()))?;
        let dst = dest_dir.join(name);
        fs::copy(src, &dst)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let safe_mode = meta.permissions().mode() & 0o777;
            fs::set_permissions(&dst, fs::Permissions::from_mode(safe_mode))?;
        }
        return Ok(());
    }
    let root_name = src.file_name().and_then(|s| s.to_str()).unwrap_or_default();
    if root_name.ends_with(".vst3") || root_name.ends_with(".clap") {
        copy_dir_recursive(src, &dest_dir.join(root_name))
    } else {
        copy_dir_recursive(src, dest_dir)
    }
}

pub(crate) fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), InstallerError> {
    let src_meta = fs::symlink_metadata(src)?;
    if src_meta.file_type().is_symlink() {
        return Err(InstallerError::Archive(format!(
            "refusing to copy symlink directory `{}`",
            src.display()
        )));
    }
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let meta = fs::symlink_metadata(&from)?;
        if meta.file_type().is_symlink() {
            return Err(InstallerError::Archive(format!(
                "refusing to copy symlink `{}`",
                from.display()
            )));
        }
        let to = dst.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if meta.is_file() {
            fs::copy(&from, &to)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let safe_mode = meta.permissions().mode() & 0o777;
                fs::set_permissions(&to, fs::Permissions::from_mode(safe_mode))?;
            }
        }
    }
    Ok(())
}

fn replace_file_atomic(src: &Path, dst: &Path) -> Result<(), InstallerError> {
    #[cfg(target_os = "windows")]
    if dst.exists() {
        let _ = fs::remove_file(dst);
    }
    fs::rename(src, dst)?;
    Ok(())
}

fn replace_dir_atomic(src: &Path, dst: &Path) -> Result<(), InstallerError> {
    let bak = if dst.exists() {
        let parent = dst.parent().unwrap_or_else(|| Path::new("."));
        let name = dst.file_name().and_then(|s| s.to_str()).unwrap_or("dir");
        let b = parent.join(format!(".{name}.old.{}", unique_stamp()));
        fs::rename(dst, &b)?;
        Some(b)
    } else {
        None
    };
    match fs::rename(src, dst) {
        Ok(()) => {
            if let Some(b) = bak {
                let _ = fs::remove_dir_all(&b);
            }
            Ok(())
        }
        Err(err) => {
            if let Some(b) = bak {
                let _ = fs::rename(&b, dst);
            }
            Err(err.into())
        }
    }
}

fn file_posix_mode(path: &Path) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            return meta.permissions().mode() & 0o777;
        }
    }
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if name == "manifold-editor"
        || name.ends_with(".sh")
        || name.ends_with(".so")
        || name.ends_with(".clap")
    {
        0o755
    } else {
        0o644
    }
}

fn set_executable(path: &Path) -> Result<(), InstallerError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

fn unique_stamp() -> u128 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    nanos ^ (std::process::id() as u128)
}
