use super::*;
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct Conflict {
    pub field: String,
    pub local: String,
    pub incoming: String,
}

#[derive(Clone, Debug)]
pub struct Sync {
    pub next: Kit,
    pub conflicts: Vec<Conflict>,
    local: Kit,
    old: Kit,
    new: Kit,
}

impl Sync {
    pub fn resolve(self, take_incoming: &[usize]) -> Result<Kit> {
        if take_incoming.iter().any(|i| *i >= self.conflicts.len()) {
            return Err("Unknown conflict.".into());
        }
        let (kit, _) = merge(self.local, &self.old, &self.new, take_incoming)?;
        kit.validate()?;
        Ok(kit)
    }
}

// Keep the variant name and order, append newly inherited items in parent order.
// Compare each field independently, except when either side removed an item.
fn merge(mut local: Kit, old: &Kit, new: &Kit, take: &[usize]) -> Result<(Kit, Vec<Conflict>)> {
    let mut conflicts = vec![];
    let mut choose = |field: String, base: &Value, ours: &Value, theirs: &Value| -> Value {
        if ours == base {
            return theirs.clone();
        }
        if theirs == base || ours == theirs {
            return ours.clone();
        }
        let incoming = take.contains(&conflicts.len());
        let display = |v: &Value| match v {
            Value::String(s) => s.clone(),
            Value::Null => "Removed".into(),
            _ => v.to_string(),
        };
        conflicts.push(Conflict {
            field,
            local: display(ours),
            incoming: display(theirs),
        });
        if incoming {
            theirs.clone()
        } else {
            ours.clone()
        }
    };
    local.tags = choose(
        "Tags".into(),
        &Value::String(old.tags.clone()),
        &Value::String(local.tags.clone()),
        &Value::String(new.tags.clone()),
    )
    .as_str()
    .unwrap()
    .into();
    let before = index(old);
    let after = index(new);
    let current = index(&local);
    let mut items = vec![];
    let mut seen = HashSet::new();
    for item in local.items.iter().chain(&new.items) {
        let id = item.id.as_str();
        if !seen.insert(id) {
            continue;
        }
        let encode = |i: Option<&&Item>| serde_json::to_value(i).map_err(|e| e.to_string());
        let base = encode(before.get(id))?;
        let mut ours = encode(current.get(id))?;
        let theirs = encode(after.get(id))?;
        if base.is_object()
            && theirs.is_object()
            && let Some(fields) = ours.as_object_mut()
        {
            for (field, v) in fields {
                *v = choose(
                    format!("{} · {field}", item.name),
                    &base[field],
                    v,
                    &theirs[field],
                );
            }
        } else {
            ours = choose(item.name.clone(), &base, &ours, &theirs);
        }
        if !ours.is_null() {
            items.push(serde_json::from_value(ours).map_err(|e| e.to_string())?);
        }
    }
    local.items = items;
    local.base = Some(new.pin());
    Ok((local, conflicts))
}

fn index(kit: &Kit) -> BTreeMap<&str, &Item> {
    kit.items.iter().map(|i| (i.id.as_str(), i)).collect()
}

impl Store {
    pub fn fork(&self, pin: &Pin, name: &str, variant: bool) -> Result<Kit> {
        let mut next = self.version(pin)?;
        next.name = name.trim().into();
        next.id = uid();
        next.revision = 0;
        next.draft = 0;
        next.base = variant.then(|| pin.clone());
        next.validate()?;
        self.copy_assets(&pin.id, &next.id, &next)?;
        self.save(&mut next)?;
        Ok(next)
    }
    pub fn sync(&self, kit: &Kit) -> Result<Sync> {
        kit.validate()?;
        let base = kit.base.as_ref().ok_or("Choose a variant first.")?;
        let old = self.version(base)?;
        let new = self.version(&self.draft(&base.id)?.pin())?;
        let (next, conflicts) = merge(kit.clone(), &old, &new, &[])?;
        self.copy_assets(&base.id, &kit.id, &new)?;
        Ok(Sync {
            next,
            conflicts,
            local: kit.clone(),
            old,
            new,
        })
    }
    fn copy_assets(&self, from: &str, to: &str, kit: &Kit) -> Result<()> {
        for (kind, hash) in kit.assets() {
            let bytes = self.verified_bytes(from, kind, hash)?;
            self.put_asset(to, kind, &bytes)?;
        }
        Ok(())
    }
}
