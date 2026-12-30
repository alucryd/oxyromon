//! Settings dialog (global or per-system). Ports `SettingsModal.svelte`.
//!
//! Each control writes its change through a GraphQL mutation and then reloads
//! the settings for the current `system_id`, mirroring the original component's
//! `reload()` behaviour.

use leptos::prelude::*;
use leptos::task::spawn_local;
use std::collections::{HashSet, VecDeque};
use wasm_bindgen::JsValue;

use crate::api::{
    add_to_list, get_raw_settings, inherit_setting, remove_from_list, report_error, set_bool,
    set_directory, set_game_subfolders, set_ore_compression_algorithm, set_ore_profile,
    set_ore_store_batch, set_ore_store_parity, set_prefer_format, set_prefer_regions,
    set_prefer_versions, set_subfolder_scheme, unset_prefer_format,
};
use crate::components::release_goals::ReleaseGoals;
use crate::model::Setting;
use crate::state::{
    ALL_REGIONS_KEY, ALL_REGIONS_SUBFOLDERS_KEY, AppState, CUSTOM_SYSTEM_KEY,
    DISCARD_CATEGORIES_KEY, DISCARD_FLAGS_KEY, DISCARD_RELEASES_KEY, ELECTION_ORDER_KEY,
    GAME_SUBFOLDERS_CHOICES, GAME_SUBFOLDERS_KEY, GROUP_SUBSYSTEMS_KEY, INFER_CLONES_KEY,
    LANGUAGES_ALL_KEY, LANGUAGES_ONE_KEY, ONE_REGIONS_KEY, ONE_REGIONS_SUBFOLDERS_KEY,
    ORE_COMPRESSION_ALGORITHM_CHOICES, ORE_COMPRESSION_ALGORITHM_KEY, ORE_PROFILE_CHOICES,
    ORE_PROFILE_KEY, ORE_STORE_BATCH_CHOICES, ORE_STORE_BATCH_KEY, ORE_STORE_KEY,
    ORE_STORE_PARITY_KEY, PREFER_FLAGS_KEY, PREFER_FORMAT_CHOICES, PREFER_FORMAT_KEY,
    PREFER_PARENTS_KEY, PREFER_REGIONS_CHOICES, PREFER_REGIONS_KEY, PREFER_VERSIONS_CHOICES,
    PREFER_VERSIONS_KEY, ROM_DIRECTORY_KEY, STRICT_ONE_REGIONS_KEY, SUBFOLDER_SCHEMES_CHOICES,
    TMP_DIRECTORY_KEY, split_list,
};
use crate::ui::{Modal, control_checked, control_number, control_tags, control_value};

/// All the local, editable copies of the settings shown in the modal.
#[derive(Clone, Copy)]
struct Local {
    one_regions: RwSignal<Vec<String>>,
    all_regions: RwSignal<Vec<String>>,
    languages_all: RwSignal<Vec<String>>,
    languages_one: RwSignal<Vec<String>>,
    discard_releases: RwSignal<Vec<String>>,
    discard_flags: RwSignal<Vec<String>>,
    discard_categories: RwSignal<Vec<String>>,
    prefer_flags: RwSignal<Vec<String>>,
    election_order: RwSignal<Vec<String>>,
    strict_one_regions: RwSignal<bool>,
    infer_clones: RwSignal<bool>,
    prefer_parents: RwSignal<bool>,
    prefer_format: RwSignal<String>,
    custom_system: RwSignal<bool>,
    group_subsystems: RwSignal<bool>,
    game_subfolders: RwSignal<String>,
    prefer_regions: RwSignal<String>,
    prefer_versions: RwSignal<String>,
    one_regions_subfolders: RwSignal<String>,
    all_regions_subfolders: RwSignal<String>,
    rom_directory: RwSignal<String>,
    tmp_directory: RwSignal<String>,
    ore_store: RwSignal<bool>,
    ore_store_batch: RwSignal<String>,
    ore_store_parity: RwSignal<String>,
    ore_profile: RwSignal<String>,
    ore_compression_algorithm: RwSignal<String>,
}

impl Local {
    fn new() -> Self {
        Self {
            one_regions: RwSignal::new(Vec::new()),
            all_regions: RwSignal::new(Vec::new()),
            languages_all: RwSignal::new(Vec::new()),
            languages_one: RwSignal::new(Vec::new()),
            discard_releases: RwSignal::new(Vec::new()),
            discard_flags: RwSignal::new(Vec::new()),
            discard_categories: RwSignal::new(Vec::new()),
            prefer_flags: RwSignal::new(Vec::new()),
            election_order: RwSignal::new(Vec::new()),
            strict_one_regions: RwSignal::new(false),
            infer_clones: RwSignal::new(false),
            prefer_parents: RwSignal::new(true),
            prefer_format: RwSignal::new(String::new()),
            custom_system: RwSignal::new(false),
            group_subsystems: RwSignal::new(true),
            game_subfolders: RwSignal::new("never".to_string()),
            prefer_regions: RwSignal::new("none".to_string()),
            prefer_versions: RwSignal::new("none".to_string()),
            one_regions_subfolders: RwSignal::new("none".to_string()),
            all_regions_subfolders: RwSignal::new("none".to_string()),
            rom_directory: RwSignal::new(String::new()),
            tmp_directory: RwSignal::new(String::new()),
            ore_store: RwSignal::new(false),
            ore_store_batch: RwSignal::new("run".to_string()),
            ore_store_parity: RwSignal::new("16".to_string()),
            ore_profile: RwSignal::new("stream".to_string()),
            ore_compression_algorithm: RwSignal::new("auto".to_string()),
        }
    }

    fn populate(&self, settings: &[Setting]) {
        let find = |key: &str| {
            settings
                .iter()
                .find(|s| s.key == key)
                .and_then(|s| s.value.clone())
        };
        let is_true = |key: &str| find(key).as_deref() == Some("true");
        let not_false = |key: &str| find(key).as_deref() != Some("false");

        self.one_regions.set(split_list(&find(ONE_REGIONS_KEY)));
        self.all_regions.set(split_list(&find(ALL_REGIONS_KEY)));
        self.languages_all.set(split_list(&find(LANGUAGES_ALL_KEY)));
        self.languages_one.set(split_list(&find(LANGUAGES_ONE_KEY)));
        self.discard_releases
            .set(split_list(&find(DISCARD_RELEASES_KEY)));
        self.discard_flags.set(split_list(&find(DISCARD_FLAGS_KEY)));
        self.discard_categories
            .set(split_list(&find(DISCARD_CATEGORIES_KEY)));
        self.prefer_flags.set(split_list(&find(PREFER_FLAGS_KEY)));
        self.election_order
            .set(split_list(&find(ELECTION_ORDER_KEY)));
        self.strict_one_regions.set(is_true(STRICT_ONE_REGIONS_KEY));
        self.infer_clones.set(is_true(INFER_CLONES_KEY));
        self.prefer_parents.set(not_false(PREFER_PARENTS_KEY));
        self.prefer_format
            .set(find(PREFER_FORMAT_KEY).unwrap_or_default());
        self.custom_system.set(is_true(CUSTOM_SYSTEM_KEY));
        self.group_subsystems.set(not_false(GROUP_SUBSYSTEMS_KEY));
        self.game_subfolders
            .set(find(GAME_SUBFOLDERS_KEY).unwrap_or_else(|| "never".to_string()));
        self.prefer_regions
            .set(find(PREFER_REGIONS_KEY).unwrap_or_else(|| "none".to_string()));
        self.prefer_versions
            .set(find(PREFER_VERSIONS_KEY).unwrap_or_else(|| "none".to_string()));
        self.one_regions_subfolders
            .set(find(ONE_REGIONS_SUBFOLDERS_KEY).unwrap_or_else(|| "none".to_string()));
        self.all_regions_subfolders
            .set(find(ALL_REGIONS_SUBFOLDERS_KEY).unwrap_or_else(|| "none".to_string()));
        self.rom_directory
            .set(find(ROM_DIRECTORY_KEY).unwrap_or_default());
        self.tmp_directory
            .set(find(TMP_DIRECTORY_KEY).unwrap_or_default());
        self.ore_store.set(is_true(ORE_STORE_KEY));
        self.ore_store_batch
            .set(find(ORE_STORE_BATCH_KEY).unwrap_or_else(|| "run".to_string()));
        self.ore_store_parity
            .set(find(ORE_STORE_PARITY_KEY).unwrap_or_else(|| "16".to_string()));
        self.ore_profile
            .set(find(ORE_PROFILE_KEY).unwrap_or_else(|| "stream".to_string()));
        self.ore_compression_algorithm
            .set(find(ORE_COMPRESSION_ALGORITHM_KEY).unwrap_or_else(|| "auto".to_string()));
    }
}

#[component]
pub fn SettingsModal(
    open: RwSignal<bool>,
    /// `None` for the global settings, `Some(id)` for a specific system.
    system_id: RwSignal<Option<i64>>,
    title: RwSignal<String>,
) -> impl IntoView {
    let state = expect_context::<AppState>();
    let local = Local::new();

    // How many times the settings were loaded since the dialog opened.
    let loads = RwSignal::new(0u32);
    let own = RwSignal::new(HashSet::new());

    let list_writes = ListWrites::default();
    provide_context(list_writes);

    // (Re)load settings for the active system into the local copies.
    let reload = Callback::new(move |_: ()| {
        let sid = system_id.get_untracked();
        let before = list_writes.0.get_value();
        spawn_local(async move {
            let found = get_raw_settings(sid).await;
            // the dialog shows another system by now
            if system_id.get_untracked() != sid {
                return;
            }
            match found {
                // A list write in flight when the fetch began, or one begun
                // or ended during it, makes it older than the tags shown:
                // the reload after the last write applies instead.
                Ok(settings) if before.1 == 0 && list_writes.0.get_value() == before => {
                    local.populate(&settings);
                    let own_settings = settings.into_iter().filter(|s| s.system_id.is_some());
                    own.set(own_settings.map(|setting| setting.key).collect());
                    loads.update(|loads| *loads += 1);
                }
                Ok(_) => {}
                Err(e) => report_error(state.notifier, "Loading settings", &e),
            }
        });
    });

    // Reload whenever the modal is opened (matches `$: if (open) loadSettings()`).
    Effect::new(move |_| {
        if open.get() {
            loads.set(0);
            reload.run(());
        }
    });

    let origins = Origins {
        system_id,
        own,
        inherit: Callback::new(move |key: &'static str| {
            let Some(id) = system_id.get_untracked() else {
                return;
            };
            spawn_local(async move {
                if let Err(e) = inherit_setting(key, id).await {
                    report_error(state.notifier, "Updating settings", &e);
                }
                reload.run(());
            });
        }),
    };

    let review_sort = move || {
        open.set(false);
        state.sort_modal_system_id.set(system_id.get_untracked());
        state.sort_modal_open.set(true);
    };

    let toggle = move |key: &'static str, value: bool| {
        let sid = system_id.get_untracked();
        spawn_local(async move {
            if let Err(e) = set_bool(key, value, sid).await {
                report_error(state.notifier, "Updating settings", &e);
            }
            reload.run(());
            // the list and the import dialog tell which systems are custom
            if key == CUSTOM_SYSTEM_KEY {
                state.systems_resource.refetch();
            }
        });
    };
    let can_be_custom = move || {
        system_id.get().is_some_and(|id| {
            state.systems.with(|systems| {
                systems
                    .iter()
                    .any(|system| system.id == id && !system.arcade)
            })
        })
    };

    let choose_game_subfolders = move |value: String| {
        let sid = system_id.get_untracked();
        spawn_local(async move {
            if let Err(e) = set_game_subfolders(&value, sid).await {
                report_error(state.notifier, "Updating settings", &e);
            }
            reload.run(());
        });
    };
    let choose_prefer_regions = move |value: String| {
        let sid = system_id.get_untracked();
        spawn_local(async move {
            if let Err(e) = set_prefer_regions(&value, sid).await {
                report_error(state.notifier, "Updating settings", &e);
            }
            reload.run(());
        });
    };
    let choose_prefer_versions = move |value: String| {
        let sid = system_id.get_untracked();
        spawn_local(async move {
            if let Err(e) = set_prefer_versions(&value, sid).await {
                report_error(state.notifier, "Updating settings", &e);
            }
            reload.run(());
        });
    };
    let choose_prefer_format = move |value: String| {
        let sid = system_id.get_untracked();
        spawn_local(async move {
            let result = if value.is_empty() {
                unset_prefer_format(sid).await
            } else {
                set_prefer_format(&value, sid).await
            };
            if let Err(e) = result {
                report_error(state.notifier, "Updating settings", &e);
            }
            reload.run(());
        });
    };
    let choose_subfolder = move |key: &'static str, value: String| {
        let sid = system_id.get_untracked();
        spawn_local(async move {
            if let Err(e) = set_subfolder_scheme(key, &value, sid).await {
                report_error(state.notifier, "Updating settings", &e);
            }
            reload.run(());
        });
    };
    let choose_ore_store_batch = move |value: String| {
        let sid = system_id.get_untracked();
        spawn_local(async move {
            if let Err(e) = set_ore_store_batch(&value, sid).await {
                report_error(state.notifier, "Updating settings", &e);
            }
            reload.run(());
        });
    };
    let choose_ore_compression_algorithm = move |value: String| {
        let sid = system_id.get_untracked();
        spawn_local(async move {
            if let Err(e) = set_ore_compression_algorithm(&value, sid).await {
                report_error(state.notifier, "Updating settings", &e);
            }
            reload.run(());
        });
    };
    let choose_ore_profile = move |value: String| {
        let sid = system_id.get_untracked();
        spawn_local(async move {
            if let Err(e) = set_ore_profile(&value, sid).await {
                report_error(state.notifier, "Updating settings", &e);
            }
            reload.run(());
        });
    };
    let change_ore_store_parity = move |ev: web_sys::Event| {
        let Some(value) = control_number(&ev, "valueAsNumber")
            .filter(|v| v.is_finite() && *v >= 0.0 && v.fract() == 0.0)
        else {
            return;
        };
        let sid = system_id.get_untracked();
        spawn_local(async move {
            if let Err(e) = set_ore_store_parity(value as u32, sid).await {
                report_error(state.notifier, "Updating settings", &e);
            }
            reload.run(());
        });
    };
    let change_directory = move |key: &'static str, value: String| {
        if value.is_empty() {
            return;
        }
        let sid = system_id.get_untracked();
        spawn_local(async move {
            if let Err(e) = set_directory(key, &value, sid).await {
                report_error(state.notifier, "Updating settings", &e);
            }
            reload.run(());
        });
    };

    view! {
        <Modal open=open title=title size="xl">
            // in here, as both settings dialogs share the scope out there, where
            // the last one's would be read by both
            {provide_context(origins)}
            <p>
                "Preferences are saved as you change them. Files only move when you sort. "
                <wa-button size="small" on:click=move |_| review_sort()>"Review sort…"</wa-button>
            </p>
            <ReleaseGoals
                system_id=system_id
                one_regions=local.one_regions
                all_regions=local.all_regions
                loads=loads
                reload=reload
                infer_clones=Callback::new(move |()| toggle(INFER_CLONES_KEY, true))
            />
            // Two columns where there is room, one when there is not.
            <div class="wa-grid wa-gap-xl" style="--min-column-size: 18rem;">
                <div class="wa-stack wa-gap-l">
                    <SettingsSection title="Regions and languages">
                        <ListField
                            label="1G1R Regions"
                            hint="Pick one release of each title from these, best first. 2 letters, uppercase, such as US or EU"
                            setting_key=ONE_REGIONS_KEY
                            items=local.one_regions
                            system_id=system_id
                            reload=reload
                        />
                        <ListField
                            label="All Regions"
                            hint="Also keep every release of these in the system folder, where ZZ stands for any. When empty, 1G1R sends the releases it does not pick to Trash"
                            setting_key=ALL_REGIONS_KEY
                            items=local.all_regions
                            system_id=system_id
                            reload=reload
                        />
                        <ListField
                            label="Languages"
                            hint="2 letters, capitalized; games that list theirs are kept only in these"
                            setting_key=LANGUAGES_ALL_KEY
                            items=local.languages_all
                            system_id=system_id
                            reload=reload
                        />
                        <ListField
                            label="1G1R Languages"
                            hint="2 letters, capitalized, best first. Only counts with language in Election Order"
                            setting_key=LANGUAGES_ONE_KEY
                            items=local.languages_one
                            system_id=system_id
                            reload=reload
                        />
                    </SettingsSection>

                    <SettingsSection title="Never keep">
                        <ListField
                            label="Discard Releases"
                            hint="Discard specific releases"
                            setting_key=DISCARD_RELEASES_KEY
                            items=local.discard_releases
                            system_id=system_id
                            reload=reload
                        />
                        <ListField
                            label="Discard Flags"
                            hint="Discard specific flags"
                            setting_key=DISCARD_FLAGS_KEY
                            items=local.discard_flags
                            system_id=system_id
                            reload=reload
                        />
                        <ListField
                            label="Discard Categories"
                            hint="Discard games in specific DAT categories"
                            setting_key=DISCARD_CATEGORIES_KEY
                            items=local.discard_categories
                            system_id=system_id
                            reload=reload
                        />
                    </SettingsSection>

                    <SettingsSection title="Folders and format">
                        <DirectoryField
                            setting_key=ROM_DIRECTORY_KEY
                            label="ROM Directory"
                            hint="Root directory where ROMs will be stored"
                            value=local.rom_directory
                            on_change=Callback::new(move |v| change_directory(ROM_DIRECTORY_KEY, v))
                        />
                        <DirectoryField
                            setting_key=TMP_DIRECTORY_KEY
                            label="TMP Directory"
                            hint="Temporary directory where ROMs will be extracted"
                            value=local.tmp_directory
                            on_change=Callback::new(move |v| change_directory(TMP_DIRECTORY_KEY, v))
                        />
                        <Show when=can_be_custom>
                            <ToggleField
                                setting_key=CUSTOM_SYSTEM_KEY
                                label="Custom System"
                                hint="Add the files it does not know as new games when you import into it, for dumps no DAT lists"
                                value=local.custom_system
                                on_toggle=Callback::new(move |v| toggle(CUSTOM_SYSTEM_KEY, v))
                            />
                        </Show>
                        <ToggleField
                            setting_key=GROUP_SUBSYSTEMS_KEY
                            label="Group Subsystems"
                            hint="Group subsystems in the main system directory (eg: PS3 DLCs and updates)"
                            value=local.group_subsystems
                            on_toggle=Callback::new(move |v| toggle(GROUP_SUBSYSTEMS_KEY, v))
                        />
                        <SelectField
                            setting_key=GAME_SUBFOLDERS_KEY
                            label="Game Subfolders"
                            hint="Store games in folders named after them: never, those of several files, or always; the discs of a game share one with their playlist"
                            value=local.game_subfolders
                            choices=&GAME_SUBFOLDERS_CHOICES
                            on_select=Callback::new(choose_game_subfolders)
                        />
                        <SelectField
                            setting_key=ONE_REGIONS_SUBFOLDERS_KEY
                            label="1G1R Subfolders"
                            hint="Store the games of the 1G1R folder in subfolders"
                            value=local.one_regions_subfolders
                            choices=&SUBFOLDER_SCHEMES_CHOICES
                            on_select=Callback::new(move |v| {
                                choose_subfolder(ONE_REGIONS_SUBFOLDERS_KEY, v)
                            })
                        />
                        <SelectField
                            setting_key=ALL_REGIONS_SUBFOLDERS_KEY
                            label="All Subfolders"
                            hint="Store the games of the system folder in subfolders"
                            value=local.all_regions_subfolders
                            choices=&SUBFOLDER_SCHEMES_CHOICES
                            on_select=Callback::new(move |v| {
                                choose_subfolder(ALL_REGIONS_SUBFOLDERS_KEY, v)
                            })
                        />
                        <SelectField
                            setting_key=PREFER_FORMAT_KEY
                            label="Prefer Format"
                            hint="Convert imported ROMs to this format for this system"
                            value=local.prefer_format
                            choices=&PREFER_FORMAT_CHOICES
                            unset_label="No conversion"
                            on_select=Callback::new(choose_prefer_format)
                        />
                    </SettingsSection>
                </div>

                <div class="wa-stack wa-gap-l">
                    <SettingsSection title="How 1G1R picks a release">
                        <ToggleField
                            setting_key=STRICT_ONE_REGIONS_KEY
                            label="Strict 1G1R"
                            hint="Pick the best release even when you do not have it, which then shows as wanted. When off, 1G1R picks among those you have"
                            value=local.strict_one_regions
                            on_toggle=Callback::new(move |v| toggle(STRICT_ONE_REGIONS_KEY, v))
                        />
                        <ToggleField
                            setting_key=INFER_CLONES_KEY
                            label="Infer Clones"
                            hint="Group releases by title when their DAT does not say which belong together"
                            value=local.infer_clones
                            on_toggle=Callback::new(move |v| toggle(INFER_CLONES_KEY, v))
                        />
                        <ListField
                            label="Election Order"
                            hint="What ranks releases for 1G1R, best first: region, language, refresh_rate"
                            setting_key=ELECTION_ORDER_KEY
                            items=local.election_order
                            system_id=system_id
                            reload=reload
                        />
                        <SelectField
                            setting_key=PREFER_REGIONS_KEY
                            label="Prefer Regions"
                            hint="Broad favors games targeting more regions, narrow favors fewer"
                            value=local.prefer_regions
                            choices=&PREFER_REGIONS_CHOICES
                            on_select=Callback::new(choose_prefer_regions)
                        />
                        <SelectField
                            setting_key=PREFER_VERSIONS_KEY
                            label="Prefer Versions"
                            hint="New favors newer revisions, old favors older"
                            value=local.prefer_versions
                            choices=&PREFER_VERSIONS_CHOICES
                            on_select=Callback::new(choose_prefer_versions)
                        />
                        <ListField
                            label="Prefer Flags"
                            hint="Favor releases with these flags in 1G1R"
                            setting_key=PREFER_FLAGS_KEY
                            items=local.prefer_flags
                            system_id=system_id
                            reload=reload
                        />
                        <ToggleField
                            setting_key=PREFER_PARENTS_KEY
                            label="Prefer Parents"
                            hint="Between equal releases, pick the one the DAT calls the parent"
                            value=local.prefer_parents
                            on_toggle=Callback::new(move |v| toggle(PREFER_PARENTS_KEY, v))
                        />
                    </SettingsSection>

                    <SettingsSection title="ORE">
                        <ToggleField
                            setting_key=ORE_STORE_KEY
                            label="ORE Store"
                            hint="Keep the system's OREs' chunks in one store, each game a thin ORE; with grouped subsystems, the base system's settings apply"
                            value=local.ore_store
                            on_toggle=Callback::new(move |v| toggle(ORE_STORE_KEY, v))
                        />
                        <SelectField
                            setting_key=ORE_STORE_BATCH_KEY
                            label="Store Batch"
                            hint="Commit a conversion's OREs to the store all at once (run) or each game alone (game)"
                            value=local.ore_store_batch
                            choices=&ORE_STORE_BATCH_CHOICES
                            on_select=Callback::new(choose_ore_store_batch)
                        />
                        <div>
                        <wa-input
                            type="number"
                            label="Store Parity"
                            hint="Parity shards per 239 data shards, 0 to 16: 16 adds 6.7% and repairs up to 16 damaged blocks in a row; existing segments follow at the next compaction"
                            min="0"
                            max="16"
                            prop:value=move || local.ore_store_parity.get()
                            on:change=change_ore_store_parity
                        ></wa-input>
                            <Origin setting_key=ORE_STORE_PARITY_KEY label="Store Parity" />
                        </div>
                        <SelectField
                            setting_key=ORE_PROFILE_KEY
                            label="ORE Profile"
                            hint="Group size: stream, 1 MiB, quicker to read, or archive, 4 MiB, smaller"
                            value=local.ore_profile
                            choices=&ORE_PROFILE_CHOICES
                            on_select=Callback::new(choose_ore_profile)
                        />
                        <SelectField
                            setting_key=ORE_COMPRESSION_ALGORITHM_KEY
                            label="ORE Compression"
                            hint="Codec: auto, LZMA2 for cartridges and Zstandard for discs and 3DS cards; zstd, quicker to read; or lzma2, smaller"
                            value=local.ore_compression_algorithm
                            choices=&ORE_COMPRESSION_ALGORITHM_CHOICES
                            on_select=Callback::new(choose_ore_compression_algorithm)
                        />
                    </SettingsSection>
                </div>
            </div>
        </Modal>
    }
}

/// A titled group of settings.
#[component]
fn SettingsSection(title: &'static str, children: Children) -> impl IntoView {
    view! {
        <div class="wa-stack wa-gap-m">
            <div class="wa-stack wa-gap-3xs">
                <strong>{title}</strong>
                <wa-divider style="--spacing: 0;"></wa-divider>
            </div>
            {children()}
        </div>
    }
}

/// The settings a system has its own values of, and how to drop one.
#[derive(Clone, Copy)]
struct Origins {
    system_id: RwSignal<Option<i64>>,
    own: RwSignal<HashSet<String>>,
    inherit: Callback<&'static str>,
}

/// Under a system's setting, whether its value is its own or the global one.
#[component]
fn Origin(setting_key: &'static str, #[prop(into)] label: String) -> impl IntoView {
    let origins = expect_context::<Origins>();
    let own = move || origins.own.with(|own| own.contains(setting_key));
    let label = StoredValue::new(label);
    view! {
        <Show when=move || origins.system_id.get().is_some()>
            <small class="setting-origin">
                <Show when=own fallback=|| "Same as the global settings">
                    "Set for this system "
                    <wa-button
                        size="small"
                        appearance="plain"
                        on:click=move |_| origins.inherit.run(setting_key)
                    >
                        "Use the global value"
                        <span class="wa-visually-hidden">
                            {move || format!(" of {}", label.get_value())}
                        </span>
                    </wa-button>
                </Show>
            </small>
        </Show>
    }
}

#[component]
fn DirectoryField(
    setting_key: &'static str,
    #[prop(into)] label: String,
    #[prop(into)] hint: String,
    value: RwSignal<String>,
    on_change: Callback<String>,
) -> impl IntoView {
    view! {
        <div>
            <wa-input
                label=label.clone()
                hint=hint
                prop:value=move || value.get()
                on:change=move |ev| {
                    let entered = control_value(&ev);
                    value.set(entered.clone());
                    on_change.run(entered);
                }
            ></wa-input>
            <Origin setting_key=setting_key label=label />
        </div>
    }
}

#[component]
fn ToggleField(
    setting_key: &'static str,
    #[prop(into)] label: String,
    #[prop(into)] hint: String,
    value: RwSignal<bool>,
    on_toggle: Callback<bool>,
) -> impl IntoView {
    view! {
        <div>
            <wa-switch
                hint=hint
                prop:checked=move || value.get()
                on:change=move |ev| {
                    let checked = control_checked(&ev);
                    value.set(checked);
                    on_toggle.run(checked);
                }
            >
                {label.clone()}
            </wa-switch>
            <Origin setting_key=setting_key label=label />
        </div>
    }
}

#[component]
fn SelectField(
    setting_key: &'static str,
    #[prop(into)] label: String,
    #[prop(into)] hint: String,
    value: RwSignal<String>,
    choices: &'static [&'static str],
    #[prop(optional, into)] unset_label: Option<String>,
    on_select: Callback<String>,
) -> impl IntoView {
    view! {
        <div>
            <wa-select
                label=label.clone()
                hint=hint
                prop:value=move || value.get()
                on:change=move |ev| {
                    let chosen = control_value(&ev);
                    value.set(chosen.clone());
                    on_select.run(chosen);
                }
            >
                {unset_label
                    .map(|l| view! { <wa-option value="">{l}</wa-option> })}
                {choices
                    .iter()
                    .map(|choice| view! { <wa-option value=*choice>{*choice}</wa-option> })
                    .collect_view()}
            </wa-select>
            <Origin setting_key=setting_key label=label />
        </div>
    }
}

/// The list settings' writes: bumped as each starts and ends, and how many
/// are in flight, so a reload can tell its snapshot predates one.
#[derive(Clone, Copy)]
struct ListWrites(StoredValue<(u64, usize)>);

impl Default for ListWrites {
    fn default() -> Self {
        Self(StoredValue::new((0, 0)))
    }
}

impl ListWrites {
    fn start(self) {
        self.0.update_value(|(epoch, in_flight)| {
            *epoch += 1;
            *in_flight += 1;
        });
    }

    fn end(self) {
        self.0.update_value(|(epoch, in_flight)| {
            *epoch += 1;
            *in_flight -= 1;
        });
    }
}

/// A free-form list of short values, entered one at a time and shown as tags.
#[component]
fn ListField(
    #[prop(into)] label: String,
    #[prop(into)] hint: String,
    setting_key: &'static str,
    items: RwSignal<Vec<String>>,
    system_id: RwSignal<Option<i64>>,
    reload: Callback<()>,
) -> impl IntoView {
    let state = expect_context::<AppState>();
    let writes = expect_context::<ListWrites>();

    // Each change is diffed against the tags last shown, set at once rather
    // than after the save, so a quick second edit sees the first. The writes
    // queue up and go one at a time, in order, and the settings reload once
    // the queue is empty.
    let queue = StoredValue::new(VecDeque::<(bool, String)>::new());
    let busy = StoredValue::new(false);
    let change = move |ev: web_sys::Event| {
        let Some(tags) = control_tags(&ev) else {
            return;
        };
        let old = items.get_untracked();
        queue.update_value(|queue| {
            queue.extend(
                tags.iter()
                    .filter(|tag| !old.contains(tag))
                    .map(|tag| (true, tag.clone())),
            );
            queue.extend(
                old.iter()
                    .filter(|tag| !tags.contains(tag))
                    .map(|tag| (false, tag.clone())),
            );
        });
        items.set(tags);
        if busy.get_value() {
            return;
        }
        busy.set_value(true);
        let sid = system_id.get_untracked();
        spawn_local(async move {
            while let Some((add, value)) = queue.try_update_value(VecDeque::pop_front).flatten() {
                writes.start();
                let result = if add {
                    add_to_list(setting_key, &value, sid).await
                } else {
                    remove_from_list(setting_key, &value, sid).await
                };
                writes.end();
                if let Err(e) = result {
                    report_error(state.notifier, "Updating settings", &e);
                }
            }
            busy.set_value(false);
            reload.run(());
        });
    };

    view! {
        <div>
            <wa-tag-input
                label=label.clone()
                hint=hint
                // values may hold commas, a DAT category's above all: Enter
                // alone ends a tag
                delimiter=""
                with-clear=""
                prop:value=move || {
                    JsValue::from(items.get().into_iter().map(JsValue::from).collect::<js_sys::Array>())
                }
                on:change=change
            ></wa-tag-input>
            <Origin setting_key=setting_key label=label />
        </div>
    }
}
