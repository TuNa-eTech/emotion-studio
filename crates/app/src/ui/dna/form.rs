use super::*;

pub(super) fn edit(s: &Studio, form: &Form, k: &Kit) -> El {
    let (name, labels): (&str, &[(&str, &str, bool)]) = match form {
        Form::Case(_) => (
            "Edit saved case",
            &[("Context", "dish=sauce, aspect=9:16", false)],
        ),
        Form::Source(_) => (
            "Reference note",
            &[
                ("Observation", "What should you remember?", true),
                ("Source", "Optional origin or timecode", false),
                ("Property", "Optional, e.g. color", false),
                ("Value", "Optional, e.g. #FFCC00", false),
            ],
        ),
        Form::RemoveCase(_) | Form::RemoveSource(_) => ("Confirm removal", &[]),
        Form::Create { .. } | Form::Details => (
            "Style details",
            &[
                ("Name", "Name your DNA", false),
                ("Description", "When should this be used?", true),
                ("Language", "Optional, e.g. ja-JP", false),
                ("Tags", "Travel, Product", false),
            ],
        ),
        Form::Group(_) => ("Group", &[("Name", "For example, Cooking cues", false)]),
        Form::Rule(..) => (
            "Rule",
            &[
                ("Instruction", "Describe what to do or avoid", true),
                (
                    "Apply when (one per line)",
                    "dish=sauce\naspect=in:9:16,4:5\nduration=range:10..45",
                    true,
                ),
                ("Priority", "must, prefer or avoid", false),
                ("Example", "What does this look like?", true),
                (
                    "Property",
                    "Optional, e.g. font_size, color or volume",
                    false,
                ),
                ("Value", "For example 48, #FFCC00 or 0.75", false),
                ("Source", "Where the idea came from", false),
            ],
        ),
    };
    let remove = matches!(form, Form::RemoveCase(_) | Form::RemoveSource(_));
    let title_text = match form {
        Form::Create { seed, .. } if seed.base.is_some() => "New variant",
        Form::Create { .. } if s.dna.current.is_some() => "Duplicate Creative DNA",
        Form::Create { .. } => "New Creative DNA",
        Form::Group(None) => "Add group",
        Form::Group(Some(_)) => "Rename group",
        Form::Rule(_, None) => "Add rule",
        Form::Rule(_, Some(_)) => "Edit rule",
        Form::RemoveCase(_) => "Remove saved case?",
        Form::RemoveSource(_) => "Remove observation?",
        _ => name,
    };
    let submit = if remove {
        "Remove"
    } else if matches!(form, Form::Create { chat: true, .. }) {
        "Create and chat"
    } else if matches!(form, Form::Create { .. }) {
        "Create style"
    } else if matches!(form, Form::Source(_)) {
        "Save observation"
    } else {
        "Save draft"
    };
    let submit_button = Button::new(submit).control_size(ControlSize::Large);
    let submit_button = if remove {
        submit_button.variant(ButtonVariant::Danger)
    } else {
        accent(submit_button, k)
    };
    let header = bar()
        .child(
            text(title_text)
                .font(title(k))
                .color(k.c.text_base)
                .grow(1.),
        )
        .child(action("dna-cancel", "Cancel", k, |s, _| {
            s.dna.form = None;
            s.dna.error = None
        }))
        .child(
            submit_button
                .on_press(|s: &mut Studio, t: &mut Tx| {
                    s.dna_submit();
                    if s.dna.form.is_none() && s.dna.tab == Tab::Chat {
                        t.focus("dna-message", false)
                    }
                })
                .build(k)
                .key("dna-submit"),
        );
    let mut list = scroll("dna-form");
    if remove {
        list = list.child(label(&s.dna.fields[0].text, k)).child(muted(
            "Saved versions and existing rules will stay unchanged.",
            k,
        ))
    }
    if let Form::Create { seed, .. } = form
        && s.dna.current.is_some()
    {
        list=list.child(muted(if seed.base.is_some(){"Starts from the last saved version and stays linked to the original."}else{"Copies this draft without linking it to the original. Sources and Chat stay with the original."},k));
    }
    let input = |i: usize| {
        let field = &s.dna.fields[i];
        let (name, hint, multi) = labels[i];
        let control = if multi {
            TextArea::new(field)
                .auto_grow(2, 6)
                .width(None)
                .label(name)
                .placeholder(hint)
                .on_edit(move |s: &mut Studio| &mut s.dna.fields[i])
                .build(k)
        } else {
            TextInput::new(field)
                .width(None)
                .label(name)
                .placeholder(hint)
                .on_edit(move |s: &mut Studio| &mut s.dna.fields[i])
                .on_submit(|s: &mut Studio, tx: &mut Tx| {
                    s.dna_submit();
                    if s.dna.form.is_none() && s.dna.tab == Tab::Chat {
                        tx.focus("dna-message", false)
                    }
                })
                .build(k)
        };
        column().child(muted(name, k)).child(
            control
                .key(format!("dna-field-{i}"))
                .fill(k.c.page)
                .border(1., k.c.border_base)
                .radius(7.),
        )
    };
    let groups: &[&[usize]] = match form {
        Form::Rule(..) => &[&[0], &[1, 3], &[4, 5], &[6]],
        Form::Create { .. } | Form::Details | Form::Source(_) => &[&[0], &[1], &[2, 3]],
        Form::Case(_) | Form::Group(_) => &[&[0]],
        _ => &[],
    };
    for indices in groups {
        list = list.child(
            row()
                .w_full()
                .gap(16.)
                .children(indices.iter().map(|&i| input(i)).collect::<Vec<_>>()),
        );
        if matches!(form, Form::Rule(..)) && indices[0] == 0 {
            let mut choices = bar().child(muted("Priority", k));
            for (key, name) in [("prefer", "Prefer"), ("must", "Must"), ("avoid", "Avoid")] {
                let active = s.dna.fields[2].text == key;
                choices = choices.child(
                    Button::new(name)
                        .pressed(active)
                        .variant(if active {
                            ButtonVariant::Neutral
                        } else {
                            ButtonVariant::Ghost
                        })
                        .control_size(ControlSize::Large)
                        .on_press(move |s: &mut Studio| s.dna.fields[2] = TextEdit::new(key))
                        .build(k)
                        .key(format!("dna-priority-{key}")),
                );
            }
            list = list.child(choices.key("dna-field-2"));
        }
    }
    lines()
        .grow(1.)
        .min_h(0.)
        .child(header)
        .child(separator(k))
        .child(list)
}
