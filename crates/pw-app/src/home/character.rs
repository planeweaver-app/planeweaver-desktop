//! The character document screen's state and operations.
//!
//! Opening a character reads its file once and keeps the draft here, in the
//! window-free application, so the screen can edit it, run a rest, place a
//! token or save it without the shell owning any rule. Every committed edit
//! writes the file through [`CharacterStore`]; a failed write leaves the draft
//! in memory, records the reason and retries on the next edit.
//!
//! The computed numbers are never recalculated here: the model's own methods
//! (`pw_core::character::Sheet`) answer them, and the `*_terms` companions
//! explain them. This module only moves values between a target and the
//! character.

use super::note::render_source;
use super::*;
use uuid::Uuid;

use pw_core::character::{
    Ability, Attack, Block, CasterKind, Character, CharacterAttribute, Condition, Die, Feature,
    HitDicePool, Item, NotesBlock, Resource, Sheet, Skill, SlotKind, Spell, SpellSlotLevel,
    Spellcasting, ValidationIssue,
};

/// The 5e sheet of an open character.
///
/// The character screen is the D&D block's screen; a character without that
/// block is opened on its common block instead, not here.
fn sheet(character: &Character) -> &Sheet {
    character
        .sheet()
        .expect("the character screen has a D&D block")
}

fn sheet_mut(character: &mut Character) -> &mut Sheet {
    character
        .sheet_mut()
        .expect("the character screen has a D&D block")
}

/// Which coin a currency field edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coin {
    Cp,
    Sp,
    Ep,
    Gp,
    Pp,
}

/// Which speed field edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedKind {
    Walk,
    Fly,
    Swim,
    Climb,
    Burrow,
}

/// One prose field of the profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileField {
    Species,
    Background,
    Alignment,
    Gender,
    Player,
    Age,
    Height,
    Weight,
    Eyes,
    Hair,
    Appearance,
    Personality,
    Ideals,
    Bonds,
    Flaws,
}

impl ProfileField {
    pub const ALL: [Self; 15] = [
        Self::Species,
        Self::Background,
        Self::Alignment,
        Self::Gender,
        Self::Player,
        Self::Age,
        Self::Height,
        Self::Weight,
        Self::Eyes,
        Self::Hair,
        Self::Appearance,
        Self::Personality,
        Self::Ideals,
        Self::Bonds,
        Self::Flaws,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Species => "character.profile.species",
            Self::Background => "character.profile.background",
            Self::Alignment => "character.profile.alignment",
            Self::Gender => "character.profile.gender",
            Self::Player => "character.profile.player",
            Self::Age => "character.profile.age",
            Self::Height => "character.profile.height",
            Self::Weight => "character.profile.weight",
            Self::Eyes => "character.profile.eyes",
            Self::Hair => "character.profile.hair",
            Self::Appearance => "character.profile.appearance",
            Self::Personality => "character.profile.personality",
            Self::Ideals => "character.profile.ideals",
            Self::Bonds => "character.profile.bonds",
            Self::Flaws => "character.profile.flaws",
        }
    }
}

/// A list row that can be deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacterRow {
    Class(usize),
    Attack(usize),
    Source(usize),
    Slot(usize),
    Spell(usize),
    Item(usize),
    Feature(usize),
    Resource(usize),
    Condition(usize),
    HitDie(usize),
}

/// One editable field of the open character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacterTarget {
    Name,
    Description,
    Notes,
    Xp,
    Profile(ProfileField),
    ClassName(usize),
    ClassSubclass(usize),
    ClassLevel(usize),
    Ability(Ability),
    HpMax,
    HpCurrent,
    HpTemporary,
    AcBase,
    AcBonus,
    AcDexCap,
    AcOverride,
    Speed(SpeedKind),
    InitiativeBonus,
    ItemName(usize),
    ItemKind(usize),
    ItemQuantity(usize),
    ItemWeight(usize),
    ItemValue(usize),
    ItemLocation(usize),
    ItemNotes(usize),
    AttackName(usize),
    AttackMagic(usize),
    AttackDamage(usize),
    AttackDamageType(usize),
    AttackRange(usize),
    AttackNotes(usize),
    SourceClass(usize),
    SourcePreparedMax(usize),
    SlotMax(usize),
    SpellName(usize),
    SpellLevel(usize),
    SpellSchool(usize),
    SpellCastingTime(usize),
    SpellRange(usize),
    SpellDuration(usize),
    SpellDamage(usize),
    SpellDescription(usize),
    FeatureName(usize),
    FeatureSource(usize),
    FeatureKind(usize),
    FeatureDescription(usize),
    ResourceName(usize),
    ResourceMax(usize),
    Currency(Coin),
    ConditionSource(usize),
    ConditionDuration(usize),
    ConditionNote(usize),
    ConcentrationSpell,
    ConcentrationNote,
}

/// The save state the top bar names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CharacterSave {
    Saved,
    Unsaved,
    Failed(String),
}

/// The character open in the document screen.
#[derive(Debug, Clone)]
pub struct OpenCharacter {
    pub character: Character,
    pub path: PathBuf,
    pub section: CharacterSection,
    pub save: CharacterSave,
    /// The block the rail points at.
    pub block: usize,
    /// The row whose inline form is open, by a stable key.
    pub expanded: Option<String>,
}

/// A notes block, resolved against the campaign's note index for drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterNotesBlockView {
    pub title: String,
    pub note: Option<Uuid>,
    pub note_title: Option<String>,
    pub source: String,
    pub missing: bool,
}

impl OpenCharacter {
    /// The character's class line, for the top bar.
    pub fn class_line(&self) -> String {
        let Some(sheet) = self.character.sheet() else {
            return pw_i18n::t("character.block.common").to_string();
        };
        let classes: Vec<String> = sheet
            .classes
            .iter()
            .filter(|class| !class.name.trim().is_empty())
            .map(|class| {
                if class.subclass.trim().is_empty() {
                    format!("{} {}", class.name, class.level)
                } else {
                    format!("{} ({}) {}", class.name, class.subclass, class.level)
                }
            })
            .collect();
        if classes.is_empty() {
            pw_i18n::t("character.no_class").to_string()
        } else {
            classes.join(" / ")
        }
    }

    /// The validation warnings, in the order the document lists them.
    pub fn issues(&self) -> Vec<ValidationIssue> {
        self.character.validate()
    }
}

impl HomeState {
    /// The store for the open campaign, when one is.
    fn character_store(&self) -> Option<CharacterStore> {
        self.opened_campaign().map(CharacterStore::from_campaign)
    }

    /// Open a character by its place in the campaign's list.
    pub fn open_character(&mut self, index: usize) -> Result<(), String> {
        let id = self
            .characters
            .get(index)
            .map(|entry| entry.character.id)
            .ok_or_else(|| pw_i18n::t("character.error.missing").to_string())?;
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        let character = store.load(id).map_err(|error| error.to_string())?;
        let path = store
            .path_of(id)
            .ok_or_else(|| pw_i18n::t("character.error.missing").to_string())?;
        let block = character
            .blocks()
            .iter()
            .position(|block| block.dnd5e().is_some())
            .unwrap_or(0);
        self.open_character = Some(OpenCharacter {
            character,
            path,
            section: CharacterSection::Summary,
            save: CharacterSave::Saved,
            block,
            expanded: None,
        });
        self.error = None;
        Ok(())
    }

    /// Create a character with a fresh id and open it.
    pub fn new_character(&mut self) -> Result<(), String> {
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        let character = store
            .create(pw_i18n::t("character.new_name"))
            .map_err(|error| error.to_string())?;
        let id = character.id;
        self.rebuild_opened(None);
        if let Some(index) = self
            .characters
            .iter()
            .position(|entry| entry.character.id == id)
        {
            self.open_character(index)
        } else {
            Err(pw_i18n::t("character.error.missing").to_string())
        }
    }

    /// Return to the campaign's Characters tab.
    pub fn close_character(&mut self) {
        if self.open_character.take().is_some() {
            self.section = HomeSection::Characters;
            self.error = None;
        }
    }

    /// The character open in the document screen, if any.
    pub fn character(&self) -> Option<&OpenCharacter> {
        self.open_character.as_ref()
    }

    /// The open character's draft, for a field to change.
    pub fn character_mut(&mut self) -> Option<&mut OpenCharacter> {
        self.open_character.as_mut()
    }

    /// Whether a character is open.
    pub fn is_character_open(&self) -> bool {
        self.open_character.is_some()
    }

    /// Switch the section the rail points at.
    pub fn set_character_section(&mut self, section: CharacterSection) {
        if let Some(open) = self.open_character.as_mut() {
            if let Some(index) = open
                .character
                .blocks()
                .iter()
                .position(|block| block.dnd5e().is_some())
            {
                open.block = index;
            }
            open.section = section;
            open.expanded = None;
        }
    }

    /// The block the rail points at.
    pub fn character_block(&self) -> usize {
        self.open_character
            .as_ref()
            .map(|open| open.block)
            .unwrap_or(0)
    }

    /// Point the rail at one block.
    pub fn set_character_block(&mut self, index: usize) {
        if let Some(open) = self.open_character.as_mut() {
            if index < open.character.blocks().len() {
                open.block = index;
                open.expanded = None;
            }
        }
    }

    /// The character category folders under `characters/`.
    pub fn character_folders(&self) -> &[String] {
        &self.character_folders
    }

    pub fn set_character_categories_editing(&mut self, editing: bool) {
        self.character_categories_editing = editing;
        if !editing {
            self.new_character_category_open = false;
        }
    }

    pub fn toggle_character_category(&mut self, folder: Option<&str>) {
        match folder {
            None => {}
            Some(folder) => {
                if let Some(index) = self
                    .character_collapsed
                    .iter()
                    .position(|name| name == folder)
                {
                    self.character_collapsed.remove(index);
                } else {
                    self.character_collapsed.push(folder.to_string());
                }
            }
        }
    }

    pub fn is_character_collapsed(&self, folder: Option<&str>) -> bool {
        match folder {
            None => false,
            Some(folder) => self.character_collapsed.iter().any(|name| name == folder),
        }
    }

    pub fn set_new_character_category_open(&mut self, open: bool) {
        self.new_character_category_open = open;
    }

    pub fn create_character_category(&mut self, name: &str) -> Result<(), String> {
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        store
            .create_folder(name)
            .map_err(|error| error.to_string())?;
        self.rebuild_opened(None);
        self.new_character_category_open = false;
        Ok(())
    }

    pub fn delete_character_category(&mut self, folder: &str) -> Result<(), String> {
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        let moved = store
            .delete_folder(folder)
            .map_err(|error| error.to_string())?;
        self.rebuild_opened(None);
        self.notice = Some(pw_i18n::t_args(
            "home.character.category.deleted",
            &[("count", &moved.to_string())],
        ));
        self.notice_action = None;
        Ok(())
    }

    pub fn move_character_to_folder(
        &mut self,
        index: usize,
        folder: Option<&str>,
    ) -> Result<(), String> {
        let id = self
            .characters
            .get(index)
            .map(|entry| entry.character.id)
            .ok_or_else(|| pw_i18n::t("character.error.missing").to_string())?;
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        store
            .move_to_folder(id, folder)
            .map_err(|error| error.to_string())?;
        self.rebuild_opened(None);
        Ok(())
    }

    pub fn move_character_in_order(&mut self, index: usize, delta: isize) -> Result<(), String> {
        let id = self
            .characters
            .get(index)
            .map(|entry| entry.character.id)
            .ok_or_else(|| pw_i18n::t("character.error.missing").to_string())?;
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        store
            .move_in_order(id, delta)
            .map_err(|error| error.to_string())?;
        self.rebuild_opened(None);
        Ok(())
    }

    pub fn rename_character(&mut self, index: usize, name: &str) -> Result<(), String> {
        let id = self
            .characters
            .get(index)
            .map(|entry| entry.character.id)
            .ok_or_else(|| pw_i18n::t("character.error.missing").to_string())?;
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        store.rename(id, name).map_err(|error| error.to_string())?;
        self.rebuild_opened(None);
        Ok(())
    }

    pub fn open_delete_character_confirm(&mut self, index: usize) -> bool {
        let Some(entry) = self.characters.get(index) else {
            return false;
        };
        self.confirm = Some(HomeConfirm::DeleteCharacter {
            id: entry.character.id,
            name: entry.character.name().to_string(),
        });
        self.menu = None;
        self.menu_at = None;
        self.error = None;
        true
    }

    pub fn delete_confirmed_character(&mut self) -> Result<String, String> {
        let Some(HomeConfirm::DeleteCharacter { id, name }) = self.confirm.clone() else {
            return Err(pw_i18n::t("home.error.nothing_to_delete").to_string());
        };
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        store.delete(id).map_err(|error| error.to_string())?;
        self.confirm = None;
        self.menu = None;
        self.menu_at = None;
        self.rebuild_opened(None);
        let message = pw_i18n::t_args("home.character.deleted", &[("name", &name)]);
        self.notice = Some(message.clone());
        self.notice_action = None;
        self.error = None;
        Ok(message)
    }

    /// Add an empty D&D 5e block and select it.
    pub fn character_add_dnd5e_block(&mut self) {
        if let Some(open) = self.open_character.as_mut() {
            open.character.add_block(Block::new_dnd5e(Sheet::default()));
            open.block = open.character.blocks().len() - 1;
            open.section = CharacterSection::Summary;
            open.save = CharacterSave::Unsaved;
        }
        self.save_character();
    }

    /// Add an empty notes block and select it.
    pub fn character_add_notes_block(&mut self) {
        if let Some(open) = self.open_character.as_mut() {
            open.character
                .add_block(Block::new_notes(NotesBlock::default()));
            open.block = open.character.blocks().len() - 1;
            open.save = CharacterSave::Unsaved;
        }
        self.save_character();
    }

    /// Remove one block, keeping the common block.
    pub fn character_remove_block(&mut self, index: usize) {
        if let Some(open) = self.open_character.as_mut() {
            if open
                .character
                .block(index)
                .is_some_and(|block| block.common().is_some())
            {
                return;
            }
            open.character.remove_block(index);
            if open.character.blocks().is_empty() {
                open.character.ensure_common();
            }
            open.block = open
                .block
                .min(open.character.blocks().len().saturating_sub(1));
            open.save = CharacterSave::Unsaved;
        }
        self.save_character();
    }

    /// Move one block one place earlier or later.
    pub fn character_move_block(&mut self, index: usize, delta: isize) {
        if let Some(open) = self.open_character.as_mut() {
            if open.character.move_block(index, delta) {
                let target = (index as isize + delta)
                    .clamp(0, open.character.blocks().len().saturating_sub(1) as isize)
                    as usize;
                if open.block == index {
                    open.block = target;
                } else if open.block == target {
                    open.block = index;
                }
                open.save = CharacterSave::Unsaved;
            }
        }
        self.save_character();
    }

    /// A notes block resolved for drawing.
    pub fn character_notes_block_view(&self, index: usize) -> Option<CharacterNotesBlockView> {
        let open = self.open_character.as_ref()?;
        let block = open.character.block(index)?;
        let notes = block.notes()?;
        let (note_title, source, missing) = match notes.note {
            Some(id) => match self.note_index.as_ref().and_then(|index| index.note(id)) {
                Some(entry) => (
                    Some(entry.note.title.clone()),
                    render_source(
                        &entry.note.body,
                        self.note_index.as_ref().expect("an index"),
                        entry,
                    ),
                    false,
                ),
                None => (None, String::new(), true),
            },
            None => (None, String::new(), false),
        };
        Some(CharacterNotesBlockView {
            title: if notes.title.trim().is_empty() {
                note_title.clone().unwrap_or_default()
            } else {
                notes.title.clone()
            },
            note: notes.note,
            note_title,
            source,
            missing,
        })
    }

    /// Attach a campaign note to a notes block, or detach it.
    pub fn character_set_notes_block_note(&mut self, index: usize, note: Option<Uuid>) {
        if let Some(open) = self.open_character.as_mut() {
            if let Some(notes) = open.character.block_mut(index).and_then(Block::notes_mut) {
                notes.note = note;
                if notes.title.trim().is_empty() {
                    if let Some(title) = note
                        .and_then(|id| self.note_index.as_ref()?.note(id))
                        .map(|entry| entry.note.title.clone())
                    {
                        notes.title = title;
                    }
                }
                open.save = CharacterSave::Unsaved;
            }
        }
        self.save_character();
    }

    /// Close the character and open the note a notes block points at.
    pub fn open_character_note(&mut self, note: Uuid) -> Result<(), String> {
        let index = self
            .notes
            .iter()
            .position(|entry| entry.note.id == note)
            .ok_or_else(|| pw_i18n::t("character.block.notes.missing").to_string())?;
        self.close_character();
        self.set_section(HomeSection::Notes);
        self.open_note(index)
    }

    /// Open or close one row's inline form.
    pub fn set_character_expanded(&mut self, key: Option<String>) {
        if let Some(open) = self.open_character.as_mut() {
            open.expanded = key;
        }
    }

    /// Save the draft, recording the reason when the write fails.
    ///
    /// A failed write leaves the draft exactly as it was; the next edit calls
    /// this again and retries. The list entry is refreshed on success so the
    /// Characters tab shows the new name and details without a rescan.
    pub fn save_character(&mut self) -> bool {
        let store = self.character_store();
        let Some(open) = self.open_character.as_mut() else {
            return false;
        };
        let Some(store) = store else {
            open.save = CharacterSave::Failed(pw_i18n::t("home.error.open_campaign").to_string());
            return false;
        };
        match store.save(&open.character) {
            Ok(path) => {
                open.path = path;
                open.save = CharacterSave::Saved;
                let saved = open.character.clone();
                if let Some(entry) = self
                    .characters
                    .iter_mut()
                    .find(|entry| entry.character.id == saved.id)
                {
                    entry.character = saved;
                }
                true
            }
            Err(error) => {
                open.save = CharacterSave::Failed(error.to_string());
                false
            }
        }
    }

    /// Change the character through one edit and save it.
    fn edit_character(&mut self, change: impl FnOnce(&mut Character)) {
        let Some(open) = self.open_character.as_mut() else {
            return;
        };
        change(&mut open.character);
        self.save_character();
    }

    /// The text a target currently holds.
    pub fn character_target_value(&self, target: CharacterTarget) -> String {
        let Some(open) = self.open_character.as_ref() else {
            return String::new();
        };
        let character = &open.character;
        let sheet = sheet(character);
        match target {
            CharacterTarget::Name => character.name().to_string(),
            CharacterTarget::Description => character
                .common()
                .map(|common| common.description.clone())
                .unwrap_or_default(),
            CharacterTarget::Notes => sheet.notes.clone(),
            CharacterTarget::Xp => sheet.profile.xp.to_string(),
            CharacterTarget::Profile(field) => {
                let profile = &sheet.profile;
                match field {
                    ProfileField::Species => profile.species.clone(),
                    ProfileField::Background => profile.background.clone(),
                    ProfileField::Alignment => profile.alignment.clone(),
                    ProfileField::Gender => profile.gender.clone(),
                    ProfileField::Player => profile.player.clone(),
                    ProfileField::Age => profile.age.clone(),
                    ProfileField::Height => profile.height.clone(),
                    ProfileField::Weight => profile.weight.clone(),
                    ProfileField::Eyes => profile.eyes.clone(),
                    ProfileField::Hair => profile.hair.clone(),
                    ProfileField::Appearance => profile.appearance.clone(),
                    ProfileField::Personality => profile.personality.clone(),
                    ProfileField::Ideals => profile.ideals.clone(),
                    ProfileField::Bonds => profile.bonds.clone(),
                    ProfileField::Flaws => profile.flaws.clone(),
                }
            }
            CharacterTarget::ClassName(index) => sheet
                .classes
                .get(index)
                .map(|class| class.name.clone())
                .unwrap_or_default(),
            CharacterTarget::ClassSubclass(index) => sheet
                .classes
                .get(index)
                .map(|class| class.subclass.clone())
                .unwrap_or_default(),
            CharacterTarget::ClassLevel(index) => sheet
                .classes
                .get(index)
                .map(|class| class.level.to_string())
                .unwrap_or_default(),
            CharacterTarget::Ability(ability) => sheet.abilities.score(ability).to_string(),
            CharacterTarget::HpMax => sheet.hit_points.max.to_string(),
            CharacterTarget::HpCurrent => sheet.hit_points.current.to_string(),
            CharacterTarget::HpTemporary => sheet.hit_points.temp.to_string(),
            CharacterTarget::AcBase => sheet.armour.base.to_string(),
            CharacterTarget::AcBonus => sheet.armour.bonus.to_string(),
            CharacterTarget::AcDexCap => sheet
                .armour
                .dexterity_cap
                .map(|cap| cap.to_string())
                .unwrap_or_default(),
            CharacterTarget::AcOverride => sheet
                .armour
                .override_total
                .map(|total| total.to_string())
                .unwrap_or_default(),
            CharacterTarget::Speed(kind) => match kind {
                SpeedKind::Walk => sheet.speed.walk,
                SpeedKind::Fly => sheet.speed.fly,
                SpeedKind::Swim => sheet.speed.swim,
                SpeedKind::Climb => sheet.speed.climb,
                SpeedKind::Burrow => sheet.speed.burrow,
            }
            .to_string(),
            CharacterTarget::InitiativeBonus => sheet.initiative.bonus.to_string(),
            CharacterTarget::ItemName(index) => sheet
                .inventory
                .get(index)
                .map(|item| item.name.clone())
                .unwrap_or_default(),
            CharacterTarget::ItemKind(index) => sheet
                .inventory
                .get(index)
                .map(|item| item.kind.clone())
                .unwrap_or_default(),
            CharacterTarget::ItemQuantity(index) => sheet
                .inventory
                .get(index)
                .map(|item| item.quantity.to_string())
                .unwrap_or_default(),
            CharacterTarget::ItemWeight(index) => sheet
                .inventory
                .get(index)
                .map(|item| item.weight_lb.to_string())
                .unwrap_or_default(),
            CharacterTarget::ItemValue(index) => sheet
                .inventory
                .get(index)
                .map(|item| item.value_gp.to_string())
                .unwrap_or_default(),
            CharacterTarget::ItemLocation(index) => sheet
                .inventory
                .get(index)
                .map(|item| item.location.clone())
                .unwrap_or_default(),
            CharacterTarget::ItemNotes(index) => sheet
                .inventory
                .get(index)
                .map(|item| item.notes.clone())
                .unwrap_or_default(),
            CharacterTarget::AttackName(index) => sheet
                .attacks
                .get(index)
                .map(|attack| attack.name.clone())
                .unwrap_or_default(),
            CharacterTarget::AttackMagic(index) => sheet
                .attacks
                .get(index)
                .map(|attack| attack.magic_bonus.to_string())
                .unwrap_or_default(),
            CharacterTarget::AttackDamage(index) => sheet
                .attacks
                .get(index)
                .map(|attack| attack.damage.clone())
                .unwrap_or_default(),
            CharacterTarget::AttackDamageType(index) => sheet
                .attacks
                .get(index)
                .map(|attack| attack.damage_type.clone())
                .unwrap_or_default(),
            CharacterTarget::AttackRange(index) => sheet
                .attacks
                .get(index)
                .map(|attack| attack.range.clone())
                .unwrap_or_default(),
            CharacterTarget::AttackNotes(index) => sheet
                .attacks
                .get(index)
                .map(|attack| attack.notes.clone())
                .unwrap_or_default(),
            CharacterTarget::SourceClass(index) => sheet
                .spellcasting
                .get(index)
                .map(|source| source.class.clone())
                .unwrap_or_default(),
            CharacterTarget::SourcePreparedMax(index) => sheet
                .spellcasting
                .get(index)
                .and_then(|source| source.prepared_max)
                .map(|max| max.to_string())
                .unwrap_or_default(),
            CharacterTarget::SlotMax(index) => sheet
                .spell_slots
                .get(index)
                .map(|slot| slot.max.to_string())
                .unwrap_or_default(),
            CharacterTarget::SpellName(index) => sheet
                .spells
                .get(index)
                .map(|spell| spell.name.clone())
                .unwrap_or_default(),
            CharacterTarget::SpellLevel(index) => sheet
                .spells
                .get(index)
                .map(|spell| spell.level.to_string())
                .unwrap_or_default(),
            CharacterTarget::SpellSchool(index) => sheet
                .spells
                .get(index)
                .map(|spell| spell.school.clone())
                .unwrap_or_default(),
            CharacterTarget::SpellCastingTime(index) => sheet
                .spells
                .get(index)
                .map(|spell| spell.casting_time.clone())
                .unwrap_or_default(),
            CharacterTarget::SpellRange(index) => sheet
                .spells
                .get(index)
                .map(|spell| spell.range.clone())
                .unwrap_or_default(),
            CharacterTarget::SpellDuration(index) => sheet
                .spells
                .get(index)
                .map(|spell| spell.duration.clone())
                .unwrap_or_default(),
            CharacterTarget::SpellDamage(index) => sheet
                .spells
                .get(index)
                .map(|spell| spell.damage.clone())
                .unwrap_or_default(),
            CharacterTarget::SpellDescription(index) => sheet
                .spells
                .get(index)
                .map(|spell| spell.description.clone())
                .unwrap_or_default(),
            CharacterTarget::FeatureName(index) => sheet
                .features
                .get(index)
                .map(|feature| feature.name.clone())
                .unwrap_or_default(),
            CharacterTarget::FeatureSource(index) => sheet
                .features
                .get(index)
                .map(|feature| feature.source.clone())
                .unwrap_or_default(),
            CharacterTarget::FeatureKind(index) => sheet
                .features
                .get(index)
                .map(|feature| feature.kind.clone())
                .unwrap_or_default(),
            CharacterTarget::FeatureDescription(index) => sheet
                .features
                .get(index)
                .map(|feature| feature.description.clone())
                .unwrap_or_default(),
            CharacterTarget::ResourceName(index) => sheet
                .resources
                .get(index)
                .map(|resource| resource.name.clone())
                .unwrap_or_default(),
            CharacterTarget::ResourceMax(index) => sheet
                .resources
                .get(index)
                .map(|resource| resource.max.to_string())
                .unwrap_or_default(),
            CharacterTarget::Currency(coin) => match coin {
                Coin::Cp => sheet.currency.cp,
                Coin::Sp => sheet.currency.sp,
                Coin::Ep => sheet.currency.ep,
                Coin::Gp => sheet.currency.gp,
                Coin::Pp => sheet.currency.pp,
            }
            .to_string(),
            CharacterTarget::ConditionSource(index) => sheet
                .conditions
                .get(index)
                .map(|condition| condition.source.clone())
                .unwrap_or_default(),
            CharacterTarget::ConditionDuration(index) => sheet
                .conditions
                .get(index)
                .map(|condition| condition.duration.clone())
                .unwrap_or_default(),
            CharacterTarget::ConditionNote(index) => sheet
                .conditions
                .get(index)
                .map(|condition| condition.note.clone())
                .unwrap_or_default(),
            CharacterTarget::ConcentrationSpell => sheet
                .concentration
                .as_ref()
                .map(|row| row.spell.clone())
                .unwrap_or_default(),
            CharacterTarget::ConcentrationNote => sheet
                .concentration
                .as_ref()
                .map(|row| row.note.clone())
                .unwrap_or_default(),
        }
    }

    /// Whether a target may be cleared by an empty value.
    pub fn character_target_optional(target: CharacterTarget) -> bool {
        matches!(
            target,
            CharacterTarget::AcDexCap
                | CharacterTarget::AcOverride
                | CharacterTarget::SourcePreparedMax(_)
        )
    }

    /// Apply typed text to one target, then save.
    pub fn apply_character_target(
        &mut self,
        target: CharacterTarget,
        text: &str,
    ) -> Result<(), String> {
        let text = text.trim().to_string();
        let parse = |value: &str| -> Result<i64, String> {
            value
                .parse::<i64>()
                .map_err(|_| pw_i18n::t("character.error.number").to_string())
        };
        let parse_u = |value: &str| -> Result<u64, String> {
            value
                .parse::<u64>()
                .map_err(|_| pw_i18n::t("character.error.number").to_string())
        };
        let parse_f = |value: &str| -> Result<f64, String> {
            value
                .parse::<f64>()
                .map_err(|_| pw_i18n::t("character.error.number").to_string())
        };
        let mut result = Ok(());
        if let Some(open) = self.open_character.as_mut() {
            if target == CharacterTarget::Description {
                open.character.ensure_common().description = text;
                open.save = CharacterSave::Unsaved;
                return Ok(());
            }
            let character = &mut open.character;
            let sheet = sheet_mut(character);
            result = match target {
                CharacterTarget::Name => {
                    if text.is_empty() {
                        Err(pw_i18n::t("character.error.name").to_string())
                    } else {
                        character.set_name(text);
                        Ok(())
                    }
                }
                CharacterTarget::Description => Ok(()),
                CharacterTarget::Notes => {
                    sheet.notes = text;
                    Ok(())
                }
                CharacterTarget::Xp => parse_u(&text).map(|value| {
                    sheet.profile.xp = value.min(u32::MAX as u64) as u32;
                }),
                CharacterTarget::Profile(field) => {
                    let profile = &mut sheet.profile;
                    match field {
                        ProfileField::Species => profile.species = text,
                        ProfileField::Background => profile.background = text,
                        ProfileField::Alignment => profile.alignment = text,
                        ProfileField::Gender => profile.gender = text,
                        ProfileField::Player => profile.player = text,
                        ProfileField::Age => profile.age = text,
                        ProfileField::Height => profile.height = text,
                        ProfileField::Weight => profile.weight = text,
                        ProfileField::Eyes => profile.eyes = text,
                        ProfileField::Hair => profile.hair = text,
                        ProfileField::Appearance => profile.appearance = text,
                        ProfileField::Personality => profile.personality = text,
                        ProfileField::Ideals => profile.ideals = text,
                        ProfileField::Bonds => profile.bonds = text,
                        ProfileField::Flaws => profile.flaws = text,
                    }
                    Ok(())
                }
                CharacterTarget::ClassName(index) => {
                    if let Some(class) = sheet.classes.get_mut(index) {
                        class.name = text;
                    }
                    Ok(())
                }
                CharacterTarget::ClassSubclass(index) => {
                    if let Some(class) = sheet.classes.get_mut(index) {
                        class.subclass = text;
                    }
                    Ok(())
                }
                CharacterTarget::ClassLevel(index) => parse_u(&text).map(|value| {
                    if let Some(class) = sheet.classes.get_mut(index) {
                        class.level = value.min(255) as u8;
                    }
                }),
                CharacterTarget::Ability(ability) => parse(&text).map(|value| {
                    *sheet.abilities.score_mut(ability) =
                        value.clamp(i16::MIN as i64, i16::MAX as i64) as i16;
                }),
                CharacterTarget::HpMax => parse(&text).map(|value| {
                    sheet.hit_points.max = value as i16;
                }),
                CharacterTarget::HpCurrent => parse(&text).map(|value| {
                    sheet.hit_points.current = value as i16;
                }),
                CharacterTarget::HpTemporary => parse(&text).map(|value| {
                    sheet.hit_points.temp = value as i16;
                }),
                CharacterTarget::AcBase => parse(&text).map(|value| {
                    sheet.armour.base = value as i16;
                }),
                CharacterTarget::AcBonus => parse(&text).map(|value| {
                    sheet.armour.bonus = value as i16;
                }),
                CharacterTarget::AcDexCap => {
                    if text.is_empty() {
                        sheet.armour.dexterity_cap = None;
                        Ok(())
                    } else {
                        parse(&text).map(|value| sheet.armour.dexterity_cap = Some(value as i16))
                    }
                }
                CharacterTarget::AcOverride => {
                    if text.is_empty() {
                        sheet.armour.override_total = None;
                        Ok(())
                    } else {
                        parse(&text).map(|value| sheet.armour.override_total = Some(value as i16))
                    }
                }
                CharacterTarget::Speed(kind) => parse_u(&text).map(|value| {
                    let value = value.min(u16::MAX as u64) as u16;
                    match kind {
                        SpeedKind::Walk => sheet.speed.walk = value,
                        SpeedKind::Fly => sheet.speed.fly = value,
                        SpeedKind::Swim => sheet.speed.swim = value,
                        SpeedKind::Climb => sheet.speed.climb = value,
                        SpeedKind::Burrow => sheet.speed.burrow = value,
                    }
                }),
                CharacterTarget::InitiativeBonus => parse(&text).map(|value| {
                    sheet.initiative.bonus = value as i16;
                }),
                CharacterTarget::ItemName(index) => {
                    if let Some(item) = sheet.inventory.get_mut(index) {
                        item.name = text;
                    }
                    Ok(())
                }
                CharacterTarget::ItemKind(index) => {
                    if let Some(item) = sheet.inventory.get_mut(index) {
                        item.kind = text;
                    }
                    Ok(())
                }
                CharacterTarget::ItemQuantity(index) => parse_u(&text).map(|value| {
                    if let Some(item) = sheet.inventory.get_mut(index) {
                        item.quantity = value.min(u32::MAX as u64) as u32;
                    }
                }),
                CharacterTarget::ItemWeight(index) => parse_f(&text).map(|value| {
                    if let Some(item) = sheet.inventory.get_mut(index) {
                        item.weight_lb = value;
                    }
                }),
                CharacterTarget::ItemValue(index) => parse_f(&text).map(|value| {
                    if let Some(item) = sheet.inventory.get_mut(index) {
                        item.value_gp = value;
                    }
                }),
                CharacterTarget::ItemLocation(index) => {
                    if let Some(item) = sheet.inventory.get_mut(index) {
                        item.location = text;
                    }
                    Ok(())
                }
                CharacterTarget::ItemNotes(index) => {
                    if let Some(item) = sheet.inventory.get_mut(index) {
                        item.notes = text;
                    }
                    Ok(())
                }
                CharacterTarget::AttackName(index) => {
                    if let Some(attack) = sheet.attacks.get_mut(index) {
                        attack.name = text;
                    }
                    Ok(())
                }
                CharacterTarget::AttackMagic(index) => parse(&text).map(|value| {
                    if let Some(attack) = sheet.attacks.get_mut(index) {
                        attack.magic_bonus = value as i16;
                    }
                }),
                CharacterTarget::AttackDamage(index) => {
                    if let Some(attack) = sheet.attacks.get_mut(index) {
                        attack.damage = text;
                    }
                    Ok(())
                }
                CharacterTarget::AttackDamageType(index) => {
                    if let Some(attack) = sheet.attacks.get_mut(index) {
                        attack.damage_type = text;
                    }
                    Ok(())
                }
                CharacterTarget::AttackRange(index) => {
                    if let Some(attack) = sheet.attacks.get_mut(index) {
                        attack.range = text;
                    }
                    Ok(())
                }
                CharacterTarget::AttackNotes(index) => {
                    if let Some(attack) = sheet.attacks.get_mut(index) {
                        attack.notes = text;
                    }
                    Ok(())
                }
                CharacterTarget::SourceClass(index) => {
                    if let Some(source) = sheet.spellcasting.get_mut(index) {
                        source.class = text;
                    }
                    Ok(())
                }
                CharacterTarget::SourcePreparedMax(index) => {
                    if text.is_empty() {
                        if let Some(source) = sheet.spellcasting.get_mut(index) {
                            source.prepared_max = None;
                        }
                        Ok(())
                    } else {
                        parse_u(&text).map(|value| {
                            if let Some(source) = sheet.spellcasting.get_mut(index) {
                                source.prepared_max = Some(value.min(255) as u8);
                            }
                        })
                    }
                }
                CharacterTarget::SlotMax(index) => parse_u(&text).map(|value| {
                    if let Some(slot) = sheet.spell_slots.get_mut(index) {
                        slot.max = value.min(255) as u8;
                    }
                }),
                CharacterTarget::SpellName(index) => {
                    if let Some(spell) = sheet.spells.get_mut(index) {
                        spell.name = text;
                    }
                    Ok(())
                }
                CharacterTarget::SpellLevel(index) => parse_u(&text).map(|value| {
                    if let Some(spell) = sheet.spells.get_mut(index) {
                        spell.level = value.min(255) as u8;
                    }
                }),
                CharacterTarget::SpellSchool(index) => {
                    if let Some(spell) = sheet.spells.get_mut(index) {
                        spell.school = text;
                    }
                    Ok(())
                }
                CharacterTarget::SpellCastingTime(index) => {
                    if let Some(spell) = sheet.spells.get_mut(index) {
                        spell.casting_time = text;
                    }
                    Ok(())
                }
                CharacterTarget::SpellRange(index) => {
                    if let Some(spell) = sheet.spells.get_mut(index) {
                        spell.range = text;
                    }
                    Ok(())
                }
                CharacterTarget::SpellDuration(index) => {
                    if let Some(spell) = sheet.spells.get_mut(index) {
                        spell.duration = text;
                    }
                    Ok(())
                }
                CharacterTarget::SpellDamage(index) => {
                    if let Some(spell) = sheet.spells.get_mut(index) {
                        spell.damage = text;
                    }
                    Ok(())
                }
                CharacterTarget::SpellDescription(index) => {
                    if let Some(spell) = sheet.spells.get_mut(index) {
                        spell.description = text;
                    }
                    Ok(())
                }
                CharacterTarget::FeatureName(index) => {
                    if let Some(feature) = sheet.features.get_mut(index) {
                        feature.name = text;
                    }
                    Ok(())
                }
                CharacterTarget::FeatureSource(index) => {
                    if let Some(feature) = sheet.features.get_mut(index) {
                        feature.source = text;
                    }
                    Ok(())
                }
                CharacterTarget::FeatureKind(index) => {
                    if let Some(feature) = sheet.features.get_mut(index) {
                        feature.kind = text;
                    }
                    Ok(())
                }
                CharacterTarget::FeatureDescription(index) => {
                    if let Some(feature) = sheet.features.get_mut(index) {
                        feature.description = text;
                    }
                    Ok(())
                }
                CharacterTarget::ResourceName(index) => {
                    if let Some(resource) = sheet.resources.get_mut(index) {
                        resource.name = text;
                    }
                    Ok(())
                }
                CharacterTarget::ResourceMax(index) => parse_u(&text).map(|value| {
                    if let Some(resource) = sheet.resources.get_mut(index) {
                        resource.max = value.min(u32::MAX as u64) as u32;
                    }
                }),
                CharacterTarget::Currency(coin) => parse_u(&text).map(|value| match coin {
                    Coin::Cp => sheet.currency.cp = value,
                    Coin::Sp => sheet.currency.sp = value,
                    Coin::Ep => sheet.currency.ep = value,
                    Coin::Gp => sheet.currency.gp = value,
                    Coin::Pp => sheet.currency.pp = value,
                }),
                CharacterTarget::ConditionSource(index) => {
                    if let Some(condition) = sheet.conditions.get_mut(index) {
                        condition.source = text;
                    }
                    Ok(())
                }
                CharacterTarget::ConditionDuration(index) => {
                    if let Some(condition) = sheet.conditions.get_mut(index) {
                        condition.duration = text;
                    }
                    Ok(())
                }
                CharacterTarget::ConditionNote(index) => {
                    if let Some(condition) = sheet.conditions.get_mut(index) {
                        condition.note = text;
                    }
                    Ok(())
                }
                CharacterTarget::ConcentrationSpell => {
                    if text.is_empty() {
                        sheet.concentration = None;
                    } else {
                        let note = sheet
                            .concentration
                            .as_ref()
                            .map(|row| row.note.clone())
                            .unwrap_or_default();
                        sheet.concentration =
                            Some(pw_core::character::Concentration { spell: text, note });
                    }
                    Ok(())
                }
                CharacterTarget::ConcentrationNote => {
                    if let Some(row) = sheet.concentration.as_mut() {
                        row.note = text;
                    }
                    Ok(())
                }
            };
            if result.is_ok() {
                open.save = CharacterSave::Unsaved;
            }
        }
        result
    }

    /// Damage the open character, taking temporary HP first.
    pub fn character_damage(&mut self, amount: i16) {
        self.edit_character(|character| sheet_mut(character).hit_points.damage(amount));
    }

    /// Heal the open character, capped at the maximum.
    pub fn character_heal(&mut self, amount: i16) {
        self.edit_character(|character| sheet_mut(character).hit_points.heal(amount));
    }

    /// Run a long rest.
    pub fn character_long_rest(&mut self) {
        self.edit_character(|character| sheet_mut(character).long_rest());
    }

    /// Run a short rest, returning the model's refusal when it has one.
    pub fn character_short_rest(
        &mut self,
        spend: &[(Uuid, u8)],
        healing: i16,
    ) -> Result<(), String> {
        let Some(open) = self.open_character.as_mut() else {
            return Err(pw_i18n::t("character.error.missing").to_string());
        };
        sheet_mut(&mut open.character).short_rest(spend, healing)?;
        self.save_character();
        Ok(())
    }

    /// Spend one hit die from a pool.
    pub fn character_spend_hit_die(&mut self, pool: Uuid) {
        self.edit_character(|character| {
            if let Some(die) = sheet_mut(character)
                .hit_dice
                .iter_mut()
                .find(|die| die.id == pool)
            {
                if die.spent < die.total {
                    die.spent += 1;
                }
            }
        });
    }

    /// Use one charge of a resource.
    pub fn character_use_resource(&mut self, index: usize) {
        self.edit_character(|character| {
            if let Some(resource) = sheet_mut(character).resources.get_mut(index) {
                resource.used = resource.used.saturating_add(1).min(resource.max);
            }
        });
    }

    /// Clear a resource's used count.
    pub fn character_reset_resource(&mut self, index: usize) {
        self.edit_character(|character| {
            if let Some(resource) = sheet_mut(character).resources.get_mut(index) {
                resource.used = 0;
            }
        });
    }

    /// Use one spell slot.
    pub fn character_use_slot(&mut self, index: usize) {
        self.edit_character(|character| {
            if let Some(slot) = sheet_mut(character).spell_slots.get_mut(index) {
                slot.used = slot.used.saturating_add(1).min(slot.max);
            }
        });
    }

    /// Clear every spell slot.
    pub fn character_reset_slots(&mut self) {
        self.edit_character(|character| {
            for slot in &mut sheet_mut(character).spell_slots {
                slot.used = 0;
            }
        });
    }

    /// Toggle a spell's prepared flag.
    pub fn character_toggle_prepared(&mut self, index: usize) {
        self.edit_character(|character| {
            if let Some(spell) = sheet_mut(character).spells.get_mut(index) {
                spell.prepared = !spell.prepared;
            }
        });
    }

    /// Toggle an item's equipped flag.
    pub fn character_toggle_equipped(&mut self, index: usize) {
        self.edit_character(|character| {
            if let Some(item) = sheet_mut(character).inventory.get_mut(index) {
                item.equipped = !item.equipped;
            }
        });
    }

    /// Toggle an item's attunement flag.
    pub fn character_toggle_attuned(&mut self, index: usize) {
        self.edit_character(|character| {
            if let Some(item) = sheet_mut(character).inventory.get_mut(index) {
                item.attuned = !item.attuned;
            }
        });
    }

    /// Add a standard condition, replacing an existing row of the same name.
    pub fn character_add_condition(&mut self, name: &str) {
        let name = name.to_string();
        self.edit_character(|character| {
            if sheet_mut(character)
                .conditions
                .iter()
                .any(|condition| condition.name == name)
            {
                return;
            }
            let exhaustion = if name == "exhaustion" { Some(1) } else { None };
            sheet_mut(character).conditions.push(Condition {
                id: Uuid::new_v4(),
                name,
                exhaustion,
                source: String::new(),
                duration: String::new(),
                note: String::new(),
                extra: Default::default(),
            });
        });
    }

    /// Set concentration, replacing the row only when it is empty.
    pub fn character_set_concentration(&mut self, spell: &str) {
        let spell = spell.trim().to_string();
        if spell.is_empty() {
            return;
        }
        self.edit_character(|character| {
            sheet_mut(character).concentration = Some(pw_core::character::Concentration {
                spell,
                note: String::new(),
            });
        });
    }

    /// Clear concentration.
    pub fn character_clear_concentration(&mut self) {
        self.edit_character(|character| sheet_mut(character).concentration = None);
    }

    /// Add an empty row of a kind and open its inline form.
    pub fn character_add_row(&mut self, row: CharacterRow) {
        let key = match row {
            CharacterRow::Class(_) => "class".to_string(),
            CharacterRow::Attack(_) => "attack".to_string(),
            CharacterRow::Source(_) => "source".to_string(),
            CharacterRow::Slot(_) => "slot".to_string(),
            CharacterRow::Spell(_) => "spell".to_string(),
            CharacterRow::Item(_) => "item".to_string(),
            CharacterRow::Feature(_) => "feature".to_string(),
            CharacterRow::Resource(_) => "resource".to_string(),
            CharacterRow::Condition(_) => "condition".to_string(),
            CharacterRow::HitDie(_) => "hitdie".to_string(),
        };
        self.edit_character(|character| {
            let sheet = sheet_mut(character);
            match row {
                CharacterRow::Class(_) => sheet.classes.push(pw_core::character::ClassLevel {
                    id: Uuid::new_v4(),
                    name: String::new(),
                    subclass: String::new(),
                    level: 1,
                    hit_die: Die::D8,
                    caster: CasterKind::None,
                    extra: Default::default(),
                }),
                CharacterRow::Attack(_) => sheet.attacks.push(Attack {
                    id: Uuid::new_v4(),
                    name: String::new(),
                    ability: Ability::Strength,
                    proficient: true,
                    magic_bonus: 0,
                    manual_total: None,
                    damage: String::new(),
                    damage_type: String::new(),
                    range: String::new(),
                    notes: String::new(),
                    extra: Default::default(),
                }),
                CharacterRow::Source(_) => sheet.spellcasting.push(Spellcasting {
                    id: Uuid::new_v4(),
                    class: String::new(),
                    ability: None,
                    attack_bonus: 0,
                    save_dc_bonus: 0,
                    prepared_max: None,
                    extra: Default::default(),
                }),
                CharacterRow::Slot(_) => sheet.spell_slots.push(SpellSlotLevel {
                    id: Uuid::new_v4(),
                    kind: SlotKind::Spell,
                    level: 1,
                    max: 0,
                    used: 0,
                    extra: Default::default(),
                }),
                CharacterRow::Spell(_) => sheet.spells.push(Spell {
                    id: Uuid::new_v4(),
                    name: String::new(),
                    level: 0,
                    school: String::new(),
                    casting_time: String::new(),
                    range: String::new(),
                    components: Default::default(),
                    duration: String::new(),
                    concentration: false,
                    ritual: false,
                    prepared: false,
                    always_prepared: false,
                    source: None,
                    attack: false,
                    save: None,
                    damage: String::new(),
                    description: String::new(),
                    extra: Default::default(),
                }),
                CharacterRow::Item(_) => sheet.inventory.push(Item {
                    id: Uuid::new_v4(),
                    name: String::new(),
                    kind: String::new(),
                    quantity: 1,
                    weight_lb: 0.0,
                    value_gp: 0.0,
                    equipped: false,
                    attuned: false,
                    requires_attunement: false,
                    location: String::new(),
                    notes: String::new(),
                    extra: Default::default(),
                }),
                CharacterRow::Feature(_) => sheet.features.push(Feature {
                    id: Uuid::new_v4(),
                    name: String::new(),
                    source: String::new(),
                    kind: String::new(),
                    description: String::new(),
                    resource: None,
                    extra: Default::default(),
                }),
                CharacterRow::Resource(_) => sheet.resources.push(Resource {
                    id: Uuid::new_v4(),
                    name: String::new(),
                    max: 1,
                    used: 0,
                    reset: "long_rest".to_string(),
                    die: None,
                    extra: Default::default(),
                }),
                CharacterRow::Condition(_) => sheet.conditions.push(Condition {
                    id: Uuid::new_v4(),
                    name: String::new(),
                    exhaustion: None,
                    source: String::new(),
                    duration: String::new(),
                    note: String::new(),
                    extra: Default::default(),
                }),
                CharacterRow::HitDie(_) => sheet.hit_dice.push(HitDicePool {
                    id: Uuid::new_v4(),
                    die: Die::D8,
                    total: 1,
                    spent: 0,
                    extra: Default::default(),
                }),
            }
        });
        self.set_character_expanded(Some(key));
    }

    /// Delete one row.
    pub fn character_delete_row(&mut self, row: CharacterRow) {
        self.edit_character(|character| {
            let sheet = sheet_mut(character);
            match row {
                CharacterRow::Class(index) => {
                    sheet.classes.remove(index);
                }
                CharacterRow::Attack(index) => {
                    sheet.attacks.remove(index);
                }
                CharacterRow::Source(index) => {
                    sheet.spellcasting.remove(index);
                }
                CharacterRow::Slot(index) => {
                    sheet.spell_slots.remove(index);
                }
                CharacterRow::Spell(index) => {
                    sheet.spells.remove(index);
                }
                CharacterRow::Item(index) => {
                    sheet.inventory.remove(index);
                }
                CharacterRow::Feature(index) => {
                    sheet.features.remove(index);
                }
                CharacterRow::Resource(index) => {
                    sheet.resources.remove(index);
                }
                CharacterRow::Condition(index) => {
                    sheet.conditions.remove(index);
                }
                CharacterRow::HitDie(index) => {
                    sheet.hit_dice.remove(index);
                }
            }
        });
    }

    /// Choose an attack's ability.
    pub fn character_set_attack_ability(&mut self, index: usize, ability: Ability) {
        self.edit_character(|character| {
            if let Some(attack) = sheet_mut(character).attacks.get_mut(index) {
                attack.ability = ability;
            }
        });
    }

    /// Choose a spellcasting source's ability, or none.
    pub fn character_set_source_ability(&mut self, index: usize, ability: Option<Ability>) {
        self.edit_character(|character| {
            if let Some(source) = sheet_mut(character).spellcasting.get_mut(index) {
                source.ability = ability;
            }
        });
    }

    /// Set a class's hit die.
    pub fn character_set_class_die(&mut self, index: usize, die: Die) {
        self.edit_character(|character| {
            if let Some(class) = sheet_mut(character).classes.get_mut(index) {
                class.hit_die = die;
            }
        });
    }

    /// Set a class's caster kind.
    pub fn character_set_class_caster(&mut self, index: usize, caster: CasterKind) {
        self.edit_character(|character| {
            if let Some(class) = sheet_mut(character).classes.get_mut(index) {
                class.caster = caster;
            }
        });
    }

    /// Set a slot row's kind.
    pub fn character_set_slot_kind(&mut self, index: usize, kind: SlotKind) {
        self.edit_character(|character| {
            if let Some(slot) = sheet_mut(character).spell_slots.get_mut(index) {
                slot.kind = kind;
            }
        });
    }

    /// Set a resource's reset trigger.
    pub fn character_set_resource_reset(&mut self, index: usize, reset: &str) {
        let reset = reset.to_string();
        self.edit_character(|character| {
            if let Some(resource) = sheet_mut(character).resources.get_mut(index) {
                resource.reset = reset;
            }
        });
    }

    /// Set a custom attribute, keeping the v1 escape hatch editable.
    pub fn character_set_attribute(&mut self, key: &str, value: &str) {
        let key = key.to_string();
        let value = value.to_string();
        self.edit_character(|character| {
            if value.is_empty() {
                character.remove_attribute(&key);
            } else {
                character.set_attribute(key, value);
            }
        });
    }

    /// Add a custom attribute row.
    pub fn character_add_attribute(&mut self) {
        self.edit_character(|character| {
            let key = pw_i18n::t("character.custom_field_new").to_string();
            if character.attribute(&key).is_none() {
                character
                    .attributes_mut()
                    .push(CharacterAttribute::text(key, ""));
            }
        });
    }

    /// The sheet's short label for a class's hit die and caster kind.
    pub fn class_summary(class: &pw_core::character::ClassLevel) -> String {
        let mut parts = vec![format!("d{}", class.hit_die.sides())];
        if class.caster != CasterKind::None {
            parts.push(
                pw_i18n::t(match class.caster {
                    CasterKind::None => "character.caster.none",
                    CasterKind::Full => "character.caster.full",
                    CasterKind::Half => "character.caster.half",
                    CasterKind::Third => "character.caster.third",
                    CasterKind::Pact => "character.caster.pact",
                })
                .to_string(),
            );
        }
        parts.join(" · ")
    }

    /// The skills a custom skill can use.
    pub fn skill_ability(skill: Skill) -> Ability {
        skill.ability()
    }

    /// The sheet's total for a target, for the inline form's computed rows.
    pub fn character_sheet(&self) -> Option<&Sheet> {
        self.open_character
            .as_ref()
            .map(|open| sheet(&open.character))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_store::library::CampaignLibrary;
    use std::path::{Path, PathBuf};

    pub(super) struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "planeweaver-character-{}-{name}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_nanos())
                    .unwrap_or(0)
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(path.join("Tomb/maps")).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn args() -> crate::Args {
        crate::Args::parse(std::iter::empty()).unwrap().unwrap()
    }

    /// A start screen over a campaign with one character on disk.
    pub(super) fn home_with_character(name: &str) -> (crate::App, TempDir) {
        let temp = TempDir::new(name);
        let campaign = temp.path().join("Tomb");
        std::fs::create_dir_all(campaign.join("characters")).unwrap();
        let character = Character::new(Uuid::new_v4(), "Rowan");
        std::fs::write(
            campaign
                .join("characters")
                .join(format!("{}.json", character.id)),
            character.to_json(),
        )
        .unwrap();
        let library = CampaignLibrary::new(
            vec![temp.path().to_path_buf()],
            temp.path().join("thumbnails"),
        );
        let mut app = crate::App::new_with_library(args(), library);
        assert!(app.home_open_campaign(0));
        (app, temp)
    }

    fn open(app: &mut crate::App) {
        assert!(app.home_open_character(0).is_ok());
        assert!(app.home_character_open());
    }

    #[test]
    fn a_new_character_opens_on_the_common_block_with_the_dnd5e_block_beside_it() {
        let (mut app, _temp) = home_with_character("blocks-new");
        open(&mut app);
        let home = app.home().unwrap();
        let open = home.character().unwrap();
        assert_eq!(open.block, 1, "a D&D character opens on its D&D block");
        assert_eq!(open.character.blocks().len(), 2);
        assert_eq!(open.character.blocks()[0].type_name(), "common");
        assert_eq!(open.character.blocks()[1].type_name(), "dnd5e");
    }

    #[test]
    fn adding_reordering_and_removing_a_block_reaches_the_file() {
        let (mut app, _temp) = home_with_character("blocks-edit");
        open(&mut app);
        let path = app.home().unwrap().character().unwrap().path.clone();
        {
            let home = app.home_mut().unwrap();
            home.character_add_notes_block();
            assert_eq!(home.character().unwrap().character.blocks().len(), 3);
            assert_eq!(home.character().unwrap().block, 2);
            assert!(home
                .character()
                .unwrap()
                .character
                .block(2)
                .unwrap()
                .notes()
                .is_some());
            home.character_move_block(2, -1);
            assert_eq!(home.character().unwrap().block, 1);
            assert_eq!(
                home.character().unwrap().character.blocks()[1].type_name(),
                "notes"
            );
            home.character_remove_block(1);
            assert_eq!(home.character().unwrap().character.blocks().len(), 2);
        }
        let body = std::fs::read_to_string(&path).unwrap();
        assert!(body.contains("\"type\": \"common\""));
        assert!(body.contains("\"type\": \"dnd5e\""));
        assert!(!body.contains("\"type\": \"notes\""));
    }

    #[test]
    fn a_notes_block_renders_the_note_it_points_at() {
        let (mut app, temp) = home_with_character("blocks-note");
        let campaign = temp.path().join("Tomb");
        std::fs::create_dir_all(campaign.join("notes")).unwrap();
        std::fs::write(
            campaign.join("notes/Gate.md"),
            "---\nid: 00000000-0000-0000-0000-0000000000aa\ntitle: The Gate\n---\n# The Gate\n\nThe gate is held by [[Rowan]].\n",
        )
        .unwrap();
        {
            let home = app.home_mut().unwrap();
            home.refresh_note_index();
        }
        open(&mut app);
        let note_id = app.home().unwrap().notes()[0].note.id;
        {
            let home = app.home_mut().unwrap();
            home.character_add_notes_block();
            home.character_set_notes_block_note(2, Some(note_id));
            let view = home.character_notes_block_view(2).unwrap();
            assert_eq!(view.note, Some(note_id));
            assert!(view.source.contains("The gate is held"));
            assert!(!view.missing);
        }
    }

    #[test]
    fn the_common_description_is_written_in_the_common_block() {
        let (mut app, _temp) = home_with_character("common-description");
        open(&mut app);
        let path = app.home().unwrap().character().unwrap().path.clone();
        {
            let home = app.home_mut().unwrap();
            home.apply_character_target(CharacterTarget::Description, "A quiet captain.")
                .unwrap();
            home.save_character();
        }
        let body = std::fs::read_to_string(&path).unwrap();
        assert!(body.contains("A quiet captain."));
        let reloaded = Character::from_json(&body).unwrap();
        assert_eq!(reloaded.common().unwrap().description, "A quiet captain.");
    }

    #[test]
    fn character_categories_are_real_folders_and_move_both_ways() {
        let (mut app, temp) = home_with_character("character-categories");
        let id = app.home().unwrap().characters()[0].character.id;
        {
            let home = app.home_mut().unwrap();
            home.create_character_category("Ruins").unwrap();
            home.move_character_to_folder(0, Some("Ruins")).unwrap();
            assert_eq!(home.character_folders(), &["Ruins".to_string()]);
            assert_eq!(home.characters()[0].folder.as_deref(), Some("Ruins"));
        }
        assert!(temp
            .path()
            .join("Tomb/characters/Ruins")
            .join(format!("{id}.json"))
            .is_file());
        {
            let home = app.home_mut().unwrap();
            home.delete_character_category("Ruins").unwrap();
            assert!(home.character_folders().is_empty());
            assert_eq!(home.characters()[0].folder, None);
        }
        assert!(!temp.path().join("Tomb/characters/Ruins").exists());
        assert!(temp
            .path()
            .join("Tomb/characters")
            .join(format!("{id}.json"))
            .is_file());
    }

    #[test]
    fn deleting_a_character_asks_first_and_removes_only_its_file() {
        let (mut app, temp) = home_with_character("character-delete");
        let id = app.home().unwrap().characters()[0].character.id;
        let path = temp
            .path()
            .join("Tomb/characters")
            .join(format!("{id}.json"));
        assert!(path.is_file());
        {
            let home = app.home_mut().unwrap();
            assert!(home.open_delete_character_confirm(0));
            assert!(home.confirm.is_some());
            home.delete_confirmed_character().unwrap();
            assert!(home.characters().is_empty());
            assert!(home.confirm.is_none());
        }
        assert!(!path.is_file());
    }

    #[test]
    fn renaming_a_character_keeps_its_id_and_path() {
        let (mut app, temp) = home_with_character("character-rename");
        let id = app.home().unwrap().characters()[0].character.id;
        let path = temp
            .path()
            .join("Tomb/characters")
            .join(format!("{id}.json"));
        {
            let home = app.home_mut().unwrap();
            home.rename_character(0, "Captain Rowan").unwrap();
            assert_eq!(home.characters()[0].character.id, id);
            assert_eq!(home.characters()[0].character.name(), "Captain Rowan");
        }
        assert!(path.is_file());
        let reloaded = Character::from_json(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(reloaded.name(), "Captain Rowan");
    }

    #[test]
    fn the_vocabulary_has_a_label_in_every_language() {
        let mut keys = Vec::new();
        for ability in Ability::ALL {
            keys.push(format!("character.ability.{}", ability.id()));
        }
        for skill in Skill::ALL {
            keys.push(format!("character.skill.{}", skill.id()));
        }
        for condition in [
            "blinded",
            "charmed",
            "deafened",
            "frightened",
            "grappled",
            "incapacitated",
            "invisible",
            "paralyzed",
            "petrified",
            "poisoned",
            "prone",
            "restrained",
            "stunned",
            "unconscious",
            "exhaustion",
        ] {
            keys.push(format!("character.condition.{condition}"));
        }
        for school in [
            "abjuration",
            "conjuration",
            "divination",
            "enchantment",
            "evocation",
            "illusion",
            "necromancy",
            "transmutation",
        ] {
            keys.push(format!("character.school.{school}"));
        }
        for key in keys {
            for language in pw_i18n::Language::ALL {
                assert_ne!(
                    pw_i18n::t_for(language, &key),
                    pw_i18n::MISSING,
                    "{key} is missing from {}",
                    language.tag()
                );
            }
        }
    }

    #[test]
    fn a_typed_edit_is_unsaved_until_the_save_and_then_reaches_the_file() {
        let (mut app, _temp) = home_with_character("typed");
        open(&mut app);
        let path = app.home().unwrap().character().unwrap().path.clone();
        let before = std::fs::read_to_string(&path).unwrap();
        {
            let home = app.home_mut().unwrap();
            home.apply_character_target(CharacterTarget::Name, "Captain Rowan")
                .unwrap();
            assert_eq!(
                home.character().unwrap().save,
                CharacterSave::Unsaved,
                "the draft is in memory, not on disk"
            );
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        assert!(app.home_mut().unwrap().save_character());
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("Captain Rowan"));
    }

    #[test]
    fn a_failed_save_keeps_the_draft_and_the_next_edit_retries() {
        let (mut app, _temp) = home_with_character("failed");
        open(&mut app);
        let path = app.home().unwrap().character().unwrap().path.clone();
        // Make the write impossible: the characters path is a file, so the
        // store cannot create its directory.
        let directory = path.parent().unwrap().to_path_buf();
        std::fs::remove_dir_all(&directory).unwrap();
        std::fs::write(&directory, b"not a directory").unwrap();
        {
            let home = app.home_mut().unwrap();
            home.apply_character_target(CharacterTarget::Name, "Unwritten")
                .unwrap();
            assert!(!home.save_character());
            assert!(matches!(
                home.character().unwrap().save,
                CharacterSave::Failed(_)
            ));
            assert_eq!(home.character().unwrap().character.name(), "Unwritten");
        }
        // Restore the directory; the next edit retries and succeeds.
        std::fs::remove_file(&directory).unwrap();
        std::fs::create_dir_all(&directory).unwrap();
        let home = app.home_mut().unwrap();
        home.apply_character_target(CharacterTarget::HpMax, "24")
            .unwrap();
        assert!(home.save_character());
        assert_eq!(
            home.character().unwrap().save,
            CharacterSave::Saved,
            "the retry cleared the error"
        );
        let body = std::fs::read_to_string(&path).unwrap();
        assert!(body.contains("Unwritten"));
        assert!(body.contains("\"max\": 24"));
    }

    #[test]
    fn a_short_rest_heals_and_resets_short_rest_resources() {
        let (mut app, _temp) = home_with_character("rest");
        open(&mut app);
        {
            let home = app.home_mut().unwrap();
            let open = home.character_mut().unwrap();
            sheet_mut(&mut open.character).hit_points.max = 20;
            sheet_mut(&mut open.character).hit_points.current = 8;
            sheet_mut(&mut open.character).resources.push(Resource {
                id: Uuid::new_v4(),
                name: "Ki".to_string(),
                max: 3,
                used: 2,
                reset: "short_rest".to_string(),
                die: None,
                extra: Default::default(),
            });
            home.save_character();
            home.character_short_rest(&[], 5).unwrap();
        }
        let home = app.home().unwrap();
        let sheet = home.character().unwrap().character.sheet().unwrap();
        assert_eq!(sheet.hit_points.current, 13);
        assert_eq!(sheet.resources[0].used, 0);
    }

    #[test]
    fn placing_a_character_token_links_the_id_name_and_avatar() {
        let (mut app, _temp) = home_with_character("token");
        open(&mut app);
        let id = app.home_place_character_token().unwrap();
        let token = app
            .document
            .tokens
            .iter()
            .find(|token| token.id == id)
            .expect("the token was placed");
        let character = &app.home().unwrap().character().unwrap().character;
        assert_eq!(token.character, Some(character.id));
        assert_eq!(token.label, character.name());
        assert_eq!(token.image, character.avatar_asset());
    }
}

#[cfg(test)]
mod section_tests {
    use super::*;

    #[test]
    fn a_row_expands_in_place_and_closes_again() {
        let (mut app, _temp) = super::tests::home_with_character("expand");
        assert!(app.home_open_character(0).is_ok());
        let home = app.home_mut().unwrap();
        home.set_character_expanded(Some("attack:0".to_string()));
        assert_eq!(
            home.character().unwrap().expanded.as_deref(),
            Some("attack:0")
        );
        home.set_character_section(CharacterSection::Combat);
        assert_eq!(
            home.character().unwrap().expanded,
            None,
            "a section change closes the open row"
        );
        home.set_character_expanded(Some("item:0".to_string()));
        home.set_character_expanded(None);
        assert_eq!(home.character().unwrap().expanded, None);
    }
}
