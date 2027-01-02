//! Drive the real Rune binary with semantic events, isolated from the user's projects.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

mod templates;

const ARCHIVE: &str = "Brand kit.zip";
const SELECT_EMOTION: &[&str] = &["agent", "menu:emotion", "wait-save"];
const EMOTION_NOTICE: &[&str] = &[
    "agent",
    "menu:emotion",
    "wait-save",
    "composer",
    "type:Shots\n1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12",
    "send",
];
const SEND_EMOTION: &[&str] = &[
    "agent",
    "menu:emotion",
    "wait-save",
    "composer",
    "type:Rename this project",
    "send",
    "allow-agent",
    "wait-save",
];
const REQUEST_IMAGES: &[&str] = &[
    "agent",
    "menu:emotion",
    "wait-save",
    "composer",
    "type:Make two images of a sunrise",
    "send",
    "allow-agent",
    "wait-save",
];
const EMOTION_ABILITY: &[&str] = &[
    "agent",
    "menu:emotion",
    "wait-save",
    "composer",
    "type:#storyboard",
    "key:Enter",
    "composer",
    "type:Morning and afternoon",
    "send",
    "allow-agent",
    "wait-save",
];
const EMOTION_REVIEW: &[&str] = &[
    "agent",
    "menu:emotion",
    "wait-save",
    "composer",
    "type:Export my video",
    "send",
    "allow-agent",
    "wait-save",
];
const CONTINUED: &[&str] = &[
    "agent",
    "menu:emotion",
    "wait-save",
    "composer",
    "type:Rename this project",
    "send",
    "allow-agent",
    "wait-save",
    "stop",
    "wait-save",
    "continue-0",
    "retry-anyway",
    "wait-save",
    "wait-save",
];
const EMOTION_DNA_SEND: &[&str] = &[
    "agent",
    "menu:emotion",
    "wait-save",
    "creative-dna",
    "dna-start",
    "dna-field-0",
    "type:Kitchen",
    "dna-submit",
    "dna-message",
    "type:Suggest a style",
    "dna-send",
    "dna-allow",
    "wait-proposal",
];
const EMOTION_BRAND_SEND: &[&str] = &[
    "agent",
    "menu:emotion",
    "wait-save",
    "brand-kits",
    "brand-start-chat",
    "brand-message",
    "type:Suggest a style",
    "brand-send",
    "brand-allow",
    "wait-proposal",
];
const CASES: &[(&str, &[&str])] = &[
    (
        "emotion-dnaready-small",
        &[
            "creative-dna",
            "dna-start",
            "dna-field-0",
            "type:Kitchen",
            "dna-submit",
            "wait-save",
        ],
    ),
    (
        "emotion-dnaready-large",
        &[
            "creative-dna",
            "dna-start",
            "dna-field-0",
            "type:Kitchen",
            "dna-submit",
            "wait-save",
        ],
    ),
    (
        "emotion-dnanotice-small",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "creative-dna",
            "dna-start",
            "dna-field-0",
            "type:Kitchen",
            "dna-submit",
            "dna-message",
            "type:Suggest a style",
            "dna-send",
        ],
    ),
    (
        "emotion-dnanotice-large",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "creative-dna",
            "dna-start",
            "dna-field-0",
            "type:Kitchen",
            "dna-submit",
            "dna-message",
            "type:Suggest a style",
            "dna-send",
        ],
    ),
    ("emotion-dnalength-small", EMOTION_DNA_SEND),
    ("emotion-dnaproposal-small", EMOTION_DNA_SEND),
    ("emotion-dnalength-large", EMOTION_DNA_SEND),
    ("emotion-dnaproposal-large", EMOTION_DNA_SEND),
    (
        "emotion-dnaspent-small",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "creative-dna",
            "dna-start",
            "dna-field-0",
            "type:Kitchen",
            "dna-submit",
        ],
    ),
    (
        "emotion-dnaspent-large",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "creative-dna",
            "dna-start",
            "dna-field-0",
            "type:Kitchen",
            "dna-submit",
        ],
    ),
    (
        "emotion-brandready-small",
        &["brand-kits", "brand-start-chat", "wait-save"],
    ),
    (
        "emotion-brandready-large",
        &["brand-kits", "brand-start-chat", "wait-save"],
    ),
    (
        "emotion-brandnotice-small",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "brand-kits",
            "brand-start-chat",
            "brand-message",
            "type:Suggest a style",
            "brand-send",
        ],
    ),
    (
        "emotion-brandnotice-large",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "brand-kits",
            "brand-start-chat",
            "brand-message",
            "type:Suggest a style",
            "brand-send",
        ],
    ),
    ("emotion-brandlength-small", EMOTION_BRAND_SEND),
    ("emotion-brandproposal-small", EMOTION_BRAND_SEND),
    ("emotion-brandlength-large", EMOTION_BRAND_SEND),
    ("emotion-brandproposal-large", EMOTION_BRAND_SEND),
    (
        "emotion-brandspent-small",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "brand-kits",
            "brand-start-chat",
        ],
    ),
    (
        "emotion-brandspent-large",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "brand-kits",
            "brand-start-chat",
        ],
    ),
    ("emotion-continued-small", CONTINUED),
    ("emotion-continued-large", CONTINUED),
    ("emotion-restart-small", SELECT_EMOTION),
    ("emotion-restart-large", SELECT_EMOTION),
    ("emotion-abilityundo-small", EMOTION_ABILITY),
    ("emotion-abilityundo-large", EMOTION_ABILITY),
    ("emotion-ability-small", EMOTION_ABILITY),
    ("emotion-ability-large", EMOTION_ABILITY),
    ("emotion-images-small", REQUEST_IMAGES),
    ("emotion-images-large", REQUEST_IMAGES),
    ("emotion-servicecheck-small", REQUEST_IMAGES),
    ("emotion-servicecheck-large", REQUEST_IMAGES),
    ("emotion-review-small", EMOTION_REVIEW),
    ("emotion-showreview-small", EMOTION_REVIEW),
    ("emotion-choices-small", SEND_EMOTION),
    ("emotion-choose-small", SEND_EMOTION),
    ("emotion-choose-large", SEND_EMOTION),
    (
        "chat-setup-small",
        &["settings", "nav-Agents", "check-codex", "wait-save"],
    ),
    (
        "chat-setup-details-small",
        &[
            "settings",
            "nav-Agents",
            "check-codex",
            "wait-save",
            "focus:setup-codex-trigger",
            "key:Enter",
            "scroll:settings-Agents",
        ],
    ),
    (
        "chat-permissions-small",
        &["settings", "nav-Agents", "focus:project-trust"],
    ),
    (
        "chat-confirm-once-small",
        &[
            "settings",
            "nav-Agents",
            "focus:project-trust",
            "key:Enter",
            "scroll:settings-Agents",
            "back-chat",
            "composer",
            "type:Check the opening",
            "send",
            "allow-agent",
            "wait-proposal",
        ],
    ),
    (
        "chat-allow-small",
        &[
            "always-allow",
            "composer",
            "type:Rename the subtitle",
            "send",
            "trust-project",
            "wait-save",
            "wait-save",
            "composer",
            "type:Check the opening",
            "send",
            "wait-proposal",
            "permission-details",
        ],
    ),
    (
        "chat-permission-small",
        &[
            "composer",
            "type:Check the opening",
            "send",
            "wait-proposal",
        ],
    ),
    (
        "chat-permission-command-small",
        &[
            "composer",
            "type:Check the workspace",
            "send",
            "wait-proposal",
        ],
    ),
    (
        "chat-permission-details-small",
        &[
            "composer",
            "type:Check the workspace",
            "send",
            "wait-proposal",
            "permission-details",
        ],
    ),
    (
        "chat-permission-next-small",
        &[
            "composer",
            "type:Check the workspace",
            "send",
            "wait-proposal",
            "permission-details",
            "allow",
            "wait-save",
        ],
    ),
    (
        "chat-permissionreply-small",
        &[
            "composer",
            "type:Check the opening",
            "send",
            "wait-proposal",
            "refuse",
            "wait-save",
            "option-Blue",
            "wait-save",
        ],
    ),
    ("emotion-review-large", EMOTION_REVIEW),
    ("emotion-out-small", SELECT_EMOTION),
    ("emotion-free-small", SELECT_EMOTION),
    ("emotion-ready-small", SELECT_EMOTION),
    ("emotion-low-small", SELECT_EMOTION),
    ("emotion-spent-small", SELECT_EMOTION),
    ("emotion-paused-small", SELECT_EMOTION),
    ("emotion-disabled-small", SELECT_EMOTION),
    ("emotion-offline-small", SELECT_EMOTION),
    ("emotion-notice-small", EMOTION_NOTICE),
    ("emotion-edit-small", SEND_EMOTION),
    ("emotion-question-small", SEND_EMOTION),
    // An agent waits for an answer while another project is open.
    ("desk-sidebar", &["new-project", "wait-save"]),
    (
        "desk-asking-small",
        &["new-project", "fold-projects", "wait-save"],
    ),
    (
        "desk-projects-small",
        &["new-project", "all-projects", "wait-save"],
    ),
    ("desk-quit-small", &["new-project", "wait-save", "quit"]),
    ("emotion-lost-small", SEND_EMOTION),
    (
        "emotion-answer-small",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "composer",
            "type:Rename this project",
            "send",
            "allow-agent",
            "wait-save",
            "option-Blue",
            "wait-save",
        ],
    ),
    (
        "emotion-stop-small",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "composer",
            "type:Rename this project",
            "send",
            "allow-agent",
            "wait-save",
            "stop",
            "wait-save",
        ],
    ),
    (
        "emotion-back-small",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "composer",
            "type:Rename this project",
            "send",
            "deny-agent",
            "wait-save",
        ],
    ),
    (
        "emotion-undo-small",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "composer",
            "type:Rename this project",
            "send",
            "allow-agent",
            "wait-save",
            "undo-turn",
            "wait-save",
        ],
    ),
    ("emotion-out-large", SELECT_EMOTION),
    ("emotion-free-large", SELECT_EMOTION),
    ("emotion-ready-large", SELECT_EMOTION),
    ("emotion-low-large", SELECT_EMOTION),
    ("emotion-spent-large", SELECT_EMOTION),
    ("emotion-paused-large", SELECT_EMOTION),
    ("emotion-disabled-large", SELECT_EMOTION),
    ("emotion-offline-large", SELECT_EMOTION),
    ("emotion-notice-large", EMOTION_NOTICE),
    ("emotion-edit-large", SEND_EMOTION),
    ("emotion-question-large", SEND_EMOTION),
    ("emotion-lost-large", SEND_EMOTION),
    (
        "emotion-answer-large",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "composer",
            "type:Rename this project",
            "send",
            "allow-agent",
            "wait-save",
            "option-Blue",
            "wait-save",
        ],
    ),
    (
        "emotion-stop-large",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "composer",
            "type:Rename this project",
            "send",
            "allow-agent",
            "wait-save",
            "stop",
            "wait-save",
        ],
    ),
    (
        "emotion-back-large",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "composer",
            "type:Rename this project",
            "send",
            "deny-agent",
            "wait-save",
        ],
    ),
    (
        "emotion-undo-large",
        &[
            "agent",
            "menu:emotion",
            "wait-save",
            "composer",
            "type:Rename this project",
            "send",
            "allow-agent",
            "wait-save",
            "undo-turn",
            "wait-save",
        ],
    ),
    ("desktop", &[]),
    ("narrow", &[]),
    ("scroll", &["start-#", "scroll"]),
    ("home", &["home"]),
    ("template-home-small", &["home"]),
    ("template-empty-small", &["video-templates"]),
    ("template-list-small", &["video-templates", "wait-save"]),
    (
        "template-details-small",
        &[
            "video-templates",
            "wait-save",
            "template-more-ad",
            "menu:details",
            "wait-save",
            "scroll:templates-details",
        ],
    ),
    (
        "template-form-small",
        &[
            "video-templates",
            "wait-save",
            "template-use-ad",
            "wait-save",
            "scroll:templates-form",
            "fill-0-slot-7",
            "type:Mua ngay hôm nay",
        ],
    ),
    (
        "template-files-small",
        &[
            "video-templates",
            "wait-save",
            "template-use-ad",
            "wait-save",
            "drop:page",
            "wait-save",
        ],
    ),
    (
        "template-review-small",
        &[
            "key:cmd+k",
            "type:Save as video template",
            "key:Enter",
            "wait-proposal",
        ],
    ),
    (
        "template-save-small",
        // On a Mac the space bar presses the focused button.
        &[
            "video-templates",
            "wait-save",
            "template-new",
            "wait-proposal",
            "focus:review-save",
            "key: ",
            "wait-save",
            "wait-save",
        ],
    ),
    (
        "template-agent-small",
        &[
            "composer",
            "type:Save this as a template",
            "send",
            "wait-proposal",
        ],
    ),
    (
        "template-proposal-small",
        &[
            "composer",
            "type:Save this as a template",
            "send",
            "wait-proposal",
            "review-template",
            "wait-proposal",
        ],
    ),
    ("search", &["search"]),
    ("settings", &["settings"]),
    ("update-ready", &["update-notice"]),
    (
        "update-sketch",
        &[
            "timeline-comment",
            "type:Keep this draft",
            "update-notice",
            "update-install",
        ],
    ),
    (
        "update-downloading",
        &["settings", "input", "type:updates", "key:Enter", "key:Tab"],
    ),
    ("update-failed", &["settings", "nav-About"]),
    ("update-current", &["settings", "nav-About"]),
    ("billing-signed-out", &["plans-credits"]),
    ("billing-free", &["plans-credits"]),
    ("billing-sandbox", &["plans-credits"]),
    (
        "billing-keyboard",
        &["key:cmd+k", "type:credits", "key:Enter"],
    ),
    ("billing-pro", &["account", "menu:billing"]),
    (
        "billing-custom",
        &["plans-credits", "top-up-usd", "key:cmd+a", "type:7"],
    ),
    (
        "billing-invalid",
        &["plans-credits", "top-up-usd", "key:cmd+a", "type:101"],
    ),
    ("generation-wallet", &["settings", "nav-Billing"]),
    (
        "generation-no-speech",
        &["composer", "type:#voiceover", "key:Enter", "wait-save"],
    ),
    (
        "generation-speech",
        &[
            "composer",
            "type:#voiceover",
            "key:Enter",
            "speech-source",
            "type:Read this sentence.",
            "wait-save",
            "wait-save",
            "gen-create",
            "wait-proposal",
            "scroll-generation",
        ],
    ),
    (
        "generation-speech-tool",
        &[
            "composer",
            "type:/tools voiceover",
            "key:Enter",
            "speech-source",
            "type:Read this sentence.",
            "wait-save",
            "wait-save",
        ],
    ),
    (
        "generation-failed",
        &[
            "composer",
            "type:/tools image gen",
            "key:Enter",
            "type:A silent city",
            "wait-save",
            "wait-save",
            "gen-create",
            "wait-proposal",
            "scroll-generation",
        ],
    ),
    (
        "generation-recover",
        &[
            "composer",
            "type:/tools image gen",
            "key:Enter",
            "type:A silent city",
            "wait-save",
            "wait-save",
            "gen-create",
            "wait-proposal",
            "scroll-generation",
            "wait-save",
            "manual-recover",
            "wait-proposal",
            "scroll-generation",
        ],
    ),
    (
        "generation-reattach",
        &[
            "composer",
            "type:/tools image gen",
            "key:Enter",
            "type:A quiet sky",
            "gen-add",
            "menu:timeline",
            "scroll-generation",
            "gen-scope-0",
            "menu:1",
            "wait-save",
            "wait-save",
            "gen-create",
            "wait-proposal",
            "scroll-generation",
            "wait-save",
            "manual-recover",
            "wait-proposal",
            "scroll-generation",
            "wait-save",
            "manual-attach",
            "gen-add",
            "menu:timeline",
            "scroll-generation",
            "gen-scope-0",
            "menu:1",
            "wait-save",
            "wait-save",
            "gen-create",
            "wait-proposal",
            "scroll-generation",
        ],
    ),
    (
        "generation-quoted",
        &[
            "composer",
            "type:Generate an image of a slot with a sign saying ‘Please insert here’.",
            "wait-save",
            "send",
            "wait-proposal",
        ],
    ),
    (
        "generation-mismatch",
        &[
            "composer",
            "type:Generate a video of a street and add audio at 2 seconds",
            "wait-save",
            "send",
            "wait-proposal",
        ],
    ),
    (
        "generation-input",
        &[
            "composer",
            "type:@current frame",
            "key:Enter",
            "time-generation-0",
            "gen-scope-0",
            "menu:1",
            "gen-role-0",
            "menu:0",
        ],
    ),
    (
        "generation-balance",
        &[
            "composer",
            "type:/tools image gen",
            "key:Enter",
            "type:Waves in the evening",
            "wait-save",
            "wait-save",
            "gen-create",
            "wait-proposal",
            "gen-back",
            "plans-credits",
            "wait-save",
            "scroll-wallet",
        ],
    ),
    (
        "generation-retry",
        &[
            "composer",
            "type:Generate an image only",
            "send",
            "wait-proposal",
            "retry-0",
            "retry-anyway",
            "wait-proposal",
        ],
    ),
    (
        "generation-quote",
        &[
            "composer",
            "type:/tools video gen",
            "key:Enter",
            "type:Waves in the evening",
            "wait-save",
            "wait-save",
        ],
    ),
    (
        "generation-wide",
        &[
            "composer",
            "type:/tools video gen",
            "key:Enter",
            "type:Waves in the evening",
            "wait-save",
            "wait-save",
        ],
    ),
    (
        "generation-short",
        &[
            "composer",
            "type:/tools video gen",
            "key:Enter",
            "type:Waves in the evening",
            "wait-save",
            "wait-save",
            "scroll-generation",
            "gen-recharge",
            "settings-back",
            "scroll-generation",
        ],
    ),
    (
        "generation-recharge",
        &[
            "composer",
            "type:/tools video gen",
            "key:Enter",
            "type:Waves in the evening",
            "wait-save",
            "wait-save",
            "scroll-generation",
            "gen-recharge",
        ],
    ),
    (
        "generation-manual",
        &[
            "composer",
            "type:/tools image gen",
            "key:Enter",
            "type:Waves in the evening",
            "wait-save",
            "wait-save",
            "gen-create",
            "gen-create",
            "wait-proposal",
            "scroll-generation",
        ],
    ),
    (
        "generation-chat",
        &[
            "composer",
            "type:Generate and insert at 12s",
            "send",
            "wait-proposal",
            "undo-turn",
            "wait-save",
            "wait-save",
        ],
    ),
    ("typing", &["settings", "input", "type:voice"]),
    ("sign-in-offline", &["account", "forward", "forward"]),
    ("chat", &["start-#"]),
    ("escape", &["start-#", "key:Escape"]),
    ("reference", &["start-@"]),
    (
        "dna-style",
        &[
            "start-@",
            "type:Bep",
            "key:Enter",
            "dna-context",
            "type:dish=sauce",
            "dna-once",
        ],
    ),
    (
        "dna-pin",
        &[
            "start-@",
            "type:Bep",
            "key:Enter",
            "dna-context",
            "type:dish=sauce",
            "dna-pin",
        ],
    ),
    (
        "dna-agent",
        &[
            "start-@",
            "type:Bep",
            "key:Enter",
            "dna-context",
            "type:dish=sauce",
            "dna-once",
            "type:Color the scene",
            "send",
            "forward",
            "forward",
            "forward",
            "forward",
            "forward",
            "undo-turn",
            "composer",
            "type:Next request",
            "send",
            "forward",
            "forward",
        ],
    ),
    (
        "dna-cancel",
        &["creative-dna", "new-dna", "type:Do not save", "dna-cancel"],
    ),
    (
        "dna-duplicate",
        &[
            "creative-dna",
            "manage-kitchen",
            "menu:copy",
            "dna-cancel",
            "dna-list",
            "manage-kitchen",
            "menu:copy",
            "dna-submit",
            "dna-publish",
            "dna-list",
        ],
    ),
    (
        "dna-scroll",
        &[
            "creative-dna",
            "open-kitchen",
            "dna-tab-References",
            "scroll-sources",
            "dna-learn",
        ],
    ),
    (
        "dna-starter",
        &[
            "creative-dna",
            "open-kitchen",
            "dna-tab-Chat",
            "dna-starter-1",
        ],
    ),
    (
        "dna-manage",
        &[
            "creative-dna",
            "manage-kitchen",
            "menu:edit",
            "dna-field-1",
            "type:Recipe videos",
            "dna-submit",
            "dna-list",
            "manage-kitchen",
            "menu:archive",
            "dna-archive",
            "unarchive-kitchen",
            "dna-publish",
        ],
    ),
    (
        "dna-delete",
        &[
            "creative-dna",
            "manage-kitchen",
            "menu:delete",
            "dna-cancel-delete",
            "dna-delete",
            "dna-do-delete",
        ],
    ),
    (
        "dna-briefs",
        &[
            "creative-dna",
            "open-kitchen",
            "dna-tab-Try",
            "dna-trials",
            "type:dish=sauce",
            "dna-save-test",
            "dna-case-edit-0",
            "type:x",
            "dna-submit",
            "dna-case-run-0",
            "dna-publish",
            "dna-trials",
            "type:unsaved",
            "dna-case-remove-0",
            "dna-submit",
            "dna-publish",
        ],
    ),
    (
        "dna-notes",
        &[
            "creative-dna",
            "open-kitchen",
            "dna-tab-References",
            "dna-add-source",
            "type:Show bubbles",
            "dna-submit",
            "dna-source-0",
            "dna-add-source",
            "type:Keep this",
            "dna-submit",
            "dna-edit-source-1",
            "dna-field-1",
            "type:Sample",
            "dna-submit",
            "dna-drop-0",
            "dna-cancel",
            "dna-drop-0",
            "dna-submit",
        ],
    ),
    (
        "dna-rules",
        &[
            "creative-dna",
            "open-kitchen",
            "dna-manage-group-0",
            "menu:rename",
            "type:x",
            "dna-submit",
            "edit-0-0",
            "dna-priority-must",
            "dna-submit",
            "dna-publish",
            "delete-0-0",
            "dna-accept",
            "dna-publish",
            "dna-manage-group-0",
            "menu:remove",
            "dna-accept",
            "dna-publish",
        ],
    ),
    (
        "dna-author",
        &[
            "creative-dna",
            "new-dna",
            "dna-field-0",
            "type:Kitchen",
            "dna-submit",
            "dna-add-group",
            "dna-field-0",
            "type:料理 · Bếp · مطبخ",
            "dna-submit",
            "dna-add-0",
            "dna-field-0",
            "type:Show thickness",
            "dna-field-1",
            "type:dish=sauce",
            "dna-submit",
            "dna-tab-Try",
            "dna-trials",
            "type:dish=sauce",
            "dna-save-test",
            "dna-publish",
        ],
    ),
    (
        "dna-sources",
        &[
            "creative-dna",
            "dna-capture",
            "dna-source-0",
            "dna-promote",
            "dna-accept",
            "dna-publish",
        ],
    ),
    (
        "dna-proposal",
        &[
            "creative-dna",
            "dna-start",
            "dna-field-0",
            "type:Kitchen",
            "dna-submit",
            "dna-message",
            "type:Keep real sounds.",
            "dna-send",
            "dna-allow",
            "wait-proposal",
            "dna-accept",
            "dna-publish",
        ],
    ),
    (
        "dna-variants",
        &[
            "creative-dna",
            "open-kitchen",
            "dna-tab-Try",
            "dna-retest",
            "dna-compare-variants",
        ],
    ),
    (
        "dna-lesson",
        &[
            "creative-dna",
            "open-kitchen",
            "dna-tab-References",
            "dna-learn",
            "dna-use",
            "dna-context",
            "type:dish=sauce",
            "dna-pin",
            "ratio",
            "menu:9:16",
            "creative-dna",
        ],
    ),
    (
        "chat-copy",
        &[
            "composer",
            "type:Rename the subtitle",
            "send",
            "wait-proposal",
            "select:b0",
            "key:cmd+c",
            "composer",
            "key:cmd+v",
        ],
    ),
    (
        "chat-reply",
        &[
            "composer",
            "type:Rename the subtitle",
            "send",
            "wait-proposal",
            "show-0",
        ],
    ),
    (
        "chat-retry",
        &[
            "focus:always-allow",
            "key:Enter",
            "composer",
            "type:Make a sound",
            "send",
            "allow-agent",
            "wait-proposal",
            "retry-0",
            "retry-anyway",
        ],
    ),
    (
        "brand-proposal",
        &[
            "brand-kits",
            "brand-start-chat",
            "brand-message",
            "type:Suggest coffee captions",
            "brand-send",
            "brand-allow",
            "wait-proposal",
            "brand-change-1",
            "brand-use-proposal",
            "brand-back",
            "brand-publish",
            "brand-use",
            "brand-project",
            "brand-review",
            "brand-apply",
            "forward",
            "forward",
        ],
    ),
    (
        "brand-audit",
        &[
            "start-@",
            "type:May Coffee",
            "key:Enter",
            "brand-project",
            "brand-pin",
            "brand-review",
            "brand-apply",
            "brand-kits",
            "brand-check-default",
            "brand-project",
            "brand-check",
        ],
    ),
    (
        "brand-exception",
        &[
            "start-@",
            "type:May Coffee",
            "key:Enter",
            "brand-project",
            "brand-check",
            "brand-keep-0",
            "brand-back",
            "brand-review",
        ],
    ),
    (
        "brand-command-menu",
        &[
            "brand-kits",
            "brand-open-may",
            "brand-chat",
            "brand-commands",
            "menu:/history",
            "brand-send",
        ],
    ),
    (
        "brand-remove",
        &[
            "brand-kits",
            "brand-open-may",
            "brand-remove-0",
            "brand-remove-cancel",
            "brand-remove-0",
            "brand-confirm-remove",
        ],
    ),
    (
        "brand-form",
        &[
            "brand-kits",
            "brand-open-may",
            "brand-edit-0",
            "brand-field-10",
            "type:BrandName",
        ],
    ),
    (
        "brand-update",
        &[
            "brand-kits",
            "brand-open-child",
            "brand-sync",
            "brand-conflict-0",
            "brand-update",
            "brand-chat",
            "brand-message",
            "type:/publish",
            "brand-send",
            "brand-confirm-publish",
            "brand-back",
        ],
    ),
    (
        "brand-sources",
        &[
            "brand-kits",
            "brand-open-may",
            "brand-chat",
            "brand-message",
            "type:/sources",
            "brand-send",
            "brand-source-url",
            "type:https://example.com",
        ],
    ),
    (
        "brand-recovery",
        &[
            "start-/",
            "type:brand",
            "key:Enter",
            "brand-open-may",
            "brand-chat",
            "brand-message",
            "type:/delete",
            "brand-send",
            "brand-confirm-delete",
            "brand-trash",
            "brand-restore-0",
            "brand-history",
            "brand-compare-1",
        ],
    ),
    (
        "brand-variant",
        &[
            "brand-kits",
            "brand-open-may",
            "brand-variant",
            "brand-fork",
            "brand-sync",
        ],
    ),
    (
        "brand-author",
        &[
            "brand-kits",
            "new-kit",
            "brand-field-0",
            "type:Mây",
            "brand-save",
            "brand-add",
            "brand-field-0",
            "type:Caption",
            "brand-field-3",
            "type:#00eefa",
            "brand-field-4",
            "type:5",
            "brand-save",
            "brand-publish",
            "brand-use",
        ],
    ),
    (
        "brand-preview",
        &[
            "start-@",
            "type:May Coffee",
            "key:Enter",
            "brand-project",
            "brand-review",
            "brand-preview",
        ],
    ),
    (
        "brand-undo",
        &[
            "start-@",
            "type:May Coffee",
            "key:Enter",
            "brand-project",
            "brand-review",
            "brand-apply",
            "timeline-undo",
        ],
    ),
    ("workflow", &["start-/"]),
    ("catalog", &["segment2"]),
    ("focus", &["focus-preview"]),
    ("chat-files", &["drop:Chat", "wait-save"]),
    ("chat-files-refused", &["drop-hidden:Chat"]),
    ("chat-files-archive", &["drop-archive:Chat", "wait-save"]),
    ("chat-files-document", &["drop-document:Chat", "wait-save"]),
    (
        "chat-files-font",
        &["key:cmd+a", "drop-font:stage", "wait-save"],
    ),
    (
        "chat-files-focus",
        &["focus-preview", "drop:stage", "wait-save"],
    ),
    (
        "font-list-small",
        &[
            "fold-Media",
            "import",
            "menu:add-fonts",
            "type:handwriting vietnamese",
            "key:Down",
            "key:Down",
            "wait-save",
        ],
    ),
    (
        "font-offline-small",
        &[
            "fold-Media",
            "import",
            "menu:add-fonts",
            "type:Pacifico",
            "key:Enter",
            "wait-save",
            "wait-save",
        ],
    ),
    (
        "font-text-small",
        &[
            "title",
            // On to the first frames with the title.
            "key:shift+Right",
            "key:shift+Right",
            "focus:font",
            "key: ",
            "type:Pacifico",
            "key:Enter",
            "wait-save",
            "wait-save",
            "wait-save",
        ],
    ),
    (
        "font-style-small",
        &[
            "title",
            "key:shift+Right",
            "key:shift+Right",
            "focus:typography",
            "key: ",
            "focus:outline-#ef4444",
            "key: ",
            "focus:text-line",
            "key:Right",
            "focus:text-wrap",
            "key: ",
            "wait-save",
            "wait-save",
            "wait-save",
        ],
    ),
    ("forward", &["forward"]),
    ("keyboard", &["key:."]),
    ("export", &["export"]),
    (
        "post",
        &[
            "key:cmd+a",
            "tab-post",
            "post-title",
            "type:Trà đá",
            "key:Enter",
            "type:Mát lạnh",
            // With every clip selected, these would copy and group them all.
            "key:cmd+d",
            "key:cmd+g",
            "copy-both",
        ],
    ),
    (
        "post-undo",
        &[
            "tab-post",
            "post-title",
            "type:Trà đá",
            "key:Enter",
            "type:Mát lạnh",
            "timeline-undo",
            "wait-save",
            // The smallest window has no room for a redo button. It is in this menu.
            "timeline-actions",
        ],
    ),
    ("cover-tab", &["preview-draw", "tab-cover"]),
    (
        "cover",
        &[
            "tab-cover",
            "cover-text",
            "type:Trà đá",
            "key:Enter",
            "cover-video-text",
            "cover-forward",
            "wait-save",
        ],
    ),
    (
        "cover-save",
        &[
            "tab-cover",
            "cover-text",
            "type:Trà đá",
            "key:Enter",
            "cover-save",
            "save:cover.jpg",
        ],
    ),
    ("post-ask", &["tab-post", "post-ask"]),
    // Delete is for the layer, not for a clip of the video.
    (
        "cover-delete",
        &[
            "tab-cover",
            "cover-text",
            "type:Trà đá",
            "key:Enter",
            "key:Delete",
            "wait-save",
        ],
    ),
    ("video-tab", &["tab-cover", "key:c"]),
];

pub fn reset_evidence(root: &Path) -> Result<()> {
    let summary = root.join("ui/cases.json");
    if summary.is_file() {
        fs::remove_file(summary)?;
    }
    for &(name, _) in CASES {
        let dir = root.join("ui").join(name);
        for filename in [
            "script.json",
            "tree.json",
            "actual.png",
            "diff.png",
            "rune.log",
        ] {
            let path = dir.join(filename);
            if path.is_file() {
                fs::remove_file(path)?;
            }
        }
    }
    Ok(())
}

pub fn run() -> Result<()> {
    let build = Command::new("cargo")
        .args([
            "build",
            "--locked",
            "-p",
            "emotion-studio",
            "--message-format=json-render-diagnostics",
        ])
        .stderr(std::process::Stdio::inherit())
        .output()?;
    ensure!(build.status.success(), "building UI failed");
    let exe = build
        .stdout
        .split(|&b| b == b'\n')
        .find_map(|line| {
            let artifact = serde_json::from_slice::<Value>(line).ok()?;
            if artifact["target"]["name"] != "emotion-studio" {
                return None;
            }
            Some(std::path::PathBuf::from(artifact["executable"].as_str()?))
        })
        .context("cargo did not report the Studio executable")?;
    let root = Path::new("out/verification/ui");
    fs::create_dir_all(root)?;
    let mut failures = vec![];
    let mut outcomes = json!({});
    for &(name, steps) in CASES {
        let dir = root.join(name);
        fs::create_dir_all(&dir)?;
        let result = check(&exe, &dir, name, steps);
        outcomes[name] = json!(if result.is_ok() { "PASS" } else { "FAIL" });
        fs::write(
            root.join("cases.json"),
            serde_json::to_vec_pretty(&outcomes)?,
        )?;
        match result {
            Ok(()) => println!("PASS ui/{name}"),
            Err(e) => {
                eprintln!("FAIL ui/{name}: {e:#}");
                failures.push(name);
            }
        }
    }
    ensure!(failures.is_empty(), "failed UI scenarios: {failures:?}");
    Ok(())
}

/// The Demo project on disk.
fn saved_project(home: &Path) -> Result<Value> {
    let file = fs::read_dir(home.join("projects"))?
        .flatten()
        .map(|entry| entry.path().join("project.json"))
        .find(|file| file.is_file())
        .context("missing Demo project")?;
    Ok(serde_json::from_slice(&fs::read(file)?)?)
}

/// What Google Fonts answers for one family, and for the sample of its name.
fn seed_fonts(folder: &Path) -> Result<()> {
    const FILE: &str = "https://fonts.gstatic.com/pacifico.ttf";
    let list = "https://fonts.googleapis.com/css2?family=Pacifico:wght@400";
    let sheet = format!(
        "@font-face {{\n  font-style: normal;\n  font-weight: 400;\n  src: url({FILE});\n}}"
    );
    let font = fs::read(crate::workspace_root().join("crates/render/assets/Inter-Medium.ttf"))?;
    fs::create_dir_all(folder)?;
    for (url, answer) in [
        (list.to_owned(), sheet.as_bytes()),
        (format!("{list}&text=Pacifico"), sheet.as_bytes()),
        (FILE.to_owned(), &font),
    ] {
        let name = url.replace(|c: char| !c.is_ascii_alphanumeric(), "_");
        fs::write(folder.join(name), answer)?;
    }
    Ok(())
}

fn seed_styles(home: &Path, variants: bool) -> Result<()> {
    for (id, name, dish) in [
        ("kitchen", "Bếp", "sauce"),
        ("jp", "Japan", "bread"),
        ("vn", "Vietnam", "cake"),
    ] {
        let dna = home.join("projects/.creative-dna").join(id);
        fs::create_dir_all(&dna)?;
        let mut profile = json!({"id":id,"name":name,"revision":1});
        if id != "kitchen" {
            profile["base"] = json!({"id":"kitchen","revision":1});
        }
        let head = json!({"format":1,"summary":profile,"draft":1,"published":true});
        fs::write(dna.join("head.json"), serde_json::to_vec(&head)?)?;
        profile["draft"] = json!(1);
        if variants {
            profile["briefs"] = json!(["dish=sauce", "dish=bread", "dish=cake"]);
        }
        profile["groups"] = json!([{"id":"g","name":"Cooking","rules":[{
            "id":"r1","instruction":"Show thickness",
            "when":[{"key":"dish","op":"eq","value":dish}]
        }]}]);
        fs::write(dna.join("v1.json"), serde_json::to_vec(&profile)?)?;
        if !variants {
            break;
        }
    }
    Ok(())
}

fn check(exe: &Path, dir: &Path, name: &str, steps: &[&str]) -> Result<()> {
    let home = tempfile::tempdir()?;
    if name.starts_with("emotion-restart-") {
        check_home(exe, dir, "emotion-cut-small", SEND_EMOTION, &home)?;
    }
    check_home(exe, dir, name, steps, &home)
}
fn check_home(
    exe: &Path,
    dir: &Path,
    name: &str,
    steps: &[&str],
    home: &tempfile::TempDir,
) -> Result<()> {
    if name == "chat-files-archive" {
        // An archive with nothing in it.
        let mut bytes = b"PK\x05\x06".to_vec();
        bytes.resize(22, 0);
        fs::write(home.path().join(ARCHIVE), bytes)?;
    }
    if matches!(
        name,
        "dna-style"
            | "dna-pin"
            | "dna-agent"
            | "dna-lesson"
            | "dna-variants"
            | "dna-duplicate"
            | "dna-scroll"
            | "dna-starter"
            | "dna-manage"
            | "dna-delete"
            | "dna-briefs"
            | "dna-notes"
            | "dna-rules"
    ) {
        seed_styles(home.path(), name == "dna-variants")?;
    }
    if matches!(
        name,
        "brand-audit"
            | "brand-undo"
            | "brand-preview"
            | "brand-exception"
            | "brand-command-menu"
            | "brand-remove"
            | "brand-form"
            | "brand-update"
            | "brand-sources"
            | "brand-recovery"
            | "brand-variant"
    ) {
        let path = home.path().join("projects/.brand-kits/may");
        let kit = json!({"format":1,"kit":{
            "id":"may","name":"Mây Coffee","revision":1,"draft":1,
            "items":[{"id":"sunset","name":"Sunset","group":"Coffee","role":"Caption",
                      "color":"#FDE123","size":0.055,"position":[0.2,0.2]}]
        }});
        fs::create_dir_all(&path)?;
        for file in ["head.json", "v1.json"] {
            fs::write(path.join(file), serde_json::to_vec(&kit)?)?;
        }
        if name == "brand-update" {
            let mut parent = kit.clone();
            parent["kit"]["revision"] = 2.into();
            parent["kit"]["draft"] = 2.into();
            parent["kit"]["items"][0]["color"] = "#336699".into();
            for file in ["head.json", "v2.json"] {
                fs::write(path.join(file), serde_json::to_vec(&parent)?)?;
            }
            let mut child = kit;
            let k = &mut child["kit"];
            k["id"] = "child".into();
            k["name"] = "Local".into();
            k["base"] = json!({"id":"may","revision":1});
            k["revision"] = 0.into();
            k["items"][0]["color"] = "#abcdef".into();
            k["items"][0]["role"] = "Vietnam".into();
            let dir = path.with_file_name("child");
            fs::create_dir_all(&dir)?;
            fs::write(dir.join("head.json"), serde_json::to_vec(&child)?)?;
        }
    }
    if name.starts_with("template-") && name != "template-empty-small" {
        templates::seed(&home.path().join("projects"))?;
    }
    let mut full = steps.to_vec();
    if name.starts_with("emotion-dnaready-") || name.starts_with("emotion-brandready-") {
        full.splice(..0, ["agent", "menu:antigravity", "wait-save"]);
    }
    if name.starts_with("desk-") {
        full.splice(..0, SEND_EMOTION.iter().copied());
    }
    if name.starts_with("emotion-abilityundo-") {
        full.extend(["wait-save", "undo-turn", "wait-save", "wait-save"]);
    }
    if matches!(name, "emotion-images-small" | "emotion-servicecheck-small") {
        full.extend(["scroll-messages-up", "wait-save"]);
    }
    if name.starts_with("emotion-showreview-") {
        full.extend(["review-0", "wait-save"]);
    }
    if name.starts_with("emotion-choose-") || name.starts_with("emotion-choices-") {
        full.extend(["scroll-choices", "wait-save"]);
        if name.starts_with("emotion-choose-") {
            full.extend([
                "option-Black",
                "done",
                "wait-save",
                "option-Dark",
                "wait-save",
            ]);
        }
    }
    let steps = &full;
    let mut extra = 0.0;
    let events: Vec<_> = steps
        .iter()
        .enumerate()
        .filter_map(|(i, key)| {
            let t = 0.1 + 0.35 * i as f64 + extra;
            if *key == "wait-proposal" {
                extra += 6.;
                return None;
            }
            // Studio saves half a second after the last change, and a scripted run ends without
            // closing the window. Needed before the end if the saved project is checked.
            if *key == "wait-save" {
                extra += 0.5;
                return None;
            }
            Some(if *key == "scroll-wallet" {
                json!({"t":t,"type":"scroll","key":"settings-Billing","dy":-900,"dur":0.2})
            } else if *key == "quit" {
                json!({"t":t,"quit_request":"user"})
            } else if *key == "scroll-choices" {
                json!({"t":t,"type":"scroll","key":"question-body-0","dy":-800,"dur":0.2})
            } else if *key == "scroll-messages-up" {
                json!({"t":t,"type":"scroll","key":"messages","dy":600,"dur":0.2})
            } else if *key == "scroll-generation" {
                json!({"t":t,"type":"scroll","key":"generation-scroll","dy":-600,"dur":0.2})
            } else if *key == "scroll-sources" {
                json!({"t":t,"type":"scroll","key":"dna-content-References","dy":-420,"dur":0.22})
            } else if *key == "scroll" {
                json!({"t":t,"type":"scroll","key":"chat-options","dy":-600,"dur":0.2})
            } else if let Some(key) = key.strip_prefix("scroll:") {
                json!({"t":t,"type":"scroll","key":key,"dy":-3000,"dur":0.2})
            } else if let Some(key) = key.strip_prefix("select:") {
                json!({"t":t,"type":"triple-click","key":key})
            } else if let Some(key) = key.strip_prefix("focus:") {
                json!({"t":t,"focus_key":key})
            } else if let Some(text) = key.strip_prefix("type:") {
                json!({"t":t,"type":"type","text":text,"every":0.01})
            } else if let Some(key) = key.strip_prefix("key:cmd+") {
                json!({"t":t,"type":"key","name":key,"cmd":true})
            } else if let Some(key) = key.strip_prefix("key:shift+") {
                json!({"t":t,"type":"key","name":key,"shift":true})
            } else if let Some(key) = key.strip_prefix("key:") {
                json!({"t":t,"type":"key","name":key})
            } else if let Some(id) = key.strip_prefix("menu:") {
                json!({"t":t,"type":"menu-pick","id":id})
            } else if let Some(key) = key.strip_prefix("drop:") {
                let file = crate::workspace_root().join("crates/app/assets/brand/mark.png");
                json!({"t":t,"drop_files":{"paths":[file],"key":key,"hover":0.1}})
            } else if let Some(key) = key.strip_prefix("drop-font:") {
                let file = crate::workspace_root().join("crates/render/assets/Inter-Medium.ttf");
                json!({"t":t,"drop_files":{"paths":[file],"key":key,"hover":0.1}})
            } else if let Some(key) = key.strip_prefix("drop-document:") {
                let file = crate::workspace_root().join("tests/ui/README.md");
                json!({"t":t,"drop_files":{"paths":[file],"key":key,"hover":0.1}})
            } else if let Some(key) = key.strip_prefix("drop-archive:") {
                let file = home.path().join(ARCHIVE);
                json!({"t":t,"drop_files":{"paths":[file],"key":key,"hover":0.1}})
            } else if let Some(key) = key.strip_prefix("drop-hidden:") {
                json!({"t":t,"drop_files":{"paths":["/missing/.env"],"key":key,"hover":0.1}})
            } else if let Some(file) = key.strip_prefix("save:") {
                json!({"t":t,"type":"file-dialog","path":home.path().join(file)})
            } else {
                json!({"t":t,"type":"tap","key":key})
            })
        })
        .collect();
    let (w, h) = if name.ends_with("-small")
        || matches!(
            name,
            "dna-style"
                | "dna-cancel"
                | "dna-duplicate"
                | "dna-scroll"
                | "dna-starter"
                | "dna-manage"
                | "dna-delete"
                | "dna-briefs"
                | "dna-notes"
                | "dna-rules"
                | "dna-author"
                | "dna-sources"
                | "dna-proposal"
                | "dna-variants"
                | "brand-preview"
                | "brand-author"
                | "brand-command-menu"
                | "brand-remove"
                | "brand-form"
                | "brand-update"
                | "brand-sources"
                | "brand-recovery"
                | "brand-variant"
                | "brand-exception"
                | "post"
                | "post-undo"
                | "cover-tab"
                | "cover"
                | "cover-delete"
                | "cover-save"
                | "post-ask"
                | "video-tab"
                | "chat-reply"
                | "chat-retry"
                | "update-ready"
                | "update-sketch"
                | "update-downloading"
                | "update-failed"
                | "update-current"
                | "billing-signed-out"
                | "billing-free"
                | "billing-sandbox"
                | "billing-keyboard"
                | "billing-custom"
                | "billing-invalid"
                | "generation-wallet"
                | "generation-no-speech"
                | "generation-speech"
                | "generation-speech-tool"
                | "generation-failed"
                | "generation-recover"
                | "generation-reattach"
                | "generation-quoted"
                | "generation-mismatch"
                | "generation-balance"
                | "generation-input"
                | "generation-quote"
                | "generation-short"
                | "generation-recharge"
                | "generation-manual"
                | "generation-chat"
                | "generation-retry"
        ) {
        (860, 560)
    } else if matches!(name, "narrow" | "scroll") {
        (1024, 650)
    } else if name == "dna-lesson" {
        // The full editor toolbar exposes the aspect ratio menu at this size.
        (1440, 900)
    } else {
        (1280, 720)
    };
    let script = dir.join("script.json");
    fs::write(
        &script,
        serde_json::to_vec_pretty(&json!({"events":events}))?,
    )?;
    let tree = dir.join("tree.json");
    let snap = dir.join("actual.png");
    let diff = dir.join("diff.png");
    let mut command = Command::new(exe);
    command.env_remove("EMOTION_STUDIO_POLAR_SANDBOX");
    command.env_remove("EMOTION_TEST_UPDATE");
    if matches!(name, "brand-form" | "update-sketch") {
        command.env("EMOTION_TEST_UPDATE", "ready");
    } else if let Some(phase) = name.strip_prefix("update-") {
        command.env("EMOTION_TEST_UPDATE", phase);
    }
    // The real checkout remains blocked in headless mode. Exercise the controls with
    // the same authenticated, loopback-only snapshots as generation scenarios.
    match name {
        "billing-signed-out" => {
            command
                .env_remove("EMOTION_STUDIO_AI_FIXTURE")
                .env_remove("EMOTION_STUDIO_API");
        }
        "billing-sandbox" => {
            command
                .env("EMOTION_STUDIO_POLAR_SANDBOX", "1")
                .env("EMOTION_STUDIO_AI_FIXTURE", "billing_free");
        }
        "billing-free" | "billing-keyboard" => {
            command.env("EMOTION_STUDIO_AI_FIXTURE", "billing_free");
        }
        "billing-pro" | "billing-custom" | "billing-invalid" => {
            command.env("EMOTION_STUDIO_AI_FIXTURE", "billing_pro");
        }
        _ => {}
    }
    let emotion = match name.starts_with("desk-") {
        true => Some("question"),
        false => name
            .strip_prefix("emotion-")
            .and_then(|n| n.split('-').next()),
    };
    if let Some(case) = emotion {
        command
            .env_remove("EMOTION_STUDIO_AI_FIXTURE")
            .env_remove("EMOTION_STUDIO_API");
        if matches!(case, "dnaready" | "brandready") {
            command.env("EMOTION_STUDIO_AGENTS", home.path().join("empty"));
        }
        if case != "out" {
            let mode = match case {
                "dnaspent" | "brandspent" => "spent",
                "abilityundo" => "ability",
                "choose" | "choices" => "choices",
                "showreview" => "review",
                "dnalength" | "brandlength" => "length",
                "images" | "servicecheck" | "ability" | "review" | "free" | "low" | "spent"
                | "lost" | "disabled" | "paused" | "offline" => case,
                "question" | "stop" | "answer" | "continued" => "question",
                "cut" | "restart" => case,
                _ => "ready",
            };
            command.env("EMOTION_STUDIO_AI_FIXTURE", format!("emotion-{mode}"));
        }
    }
    let generation_chat = matches!(
        name,
        "generation-chat" | "generation-retry" | "generation-quoted" | "generation-mismatch"
    );
    if name.starts_with("generation-") {
        command.env(
            "EMOTION_STUDIO_AI_FIXTURE",
            match name {
                "generation-chat" | "generation-mismatch" => "long",
                "generation-reattach" => "asset_expired",
                "generation-failed" => "failed",
                "generation-recover" => "absent",
                "generation-speech" | "generation-speech-tool" => "speech",
                "generation-retry" => "lost",
                "generation-short" | "generation-recharge" => "short",
                _ => "pro",
            },
        );
        if !generation_chat {
            command.arg("--realtime");
        }
    }
    if generation_chat
        || name.starts_with("chat-")
        || matches!(name, "dna-agent" | "dna-proposal" | "brand-proposal")
        || matches!(name, "template-agent-small" | "template-proposal-small")
    {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let agents = home.path().join("agents");
            fs::create_dir(&agents)?;
            let stub = agents.join("claude");
            fs::copy(
                crate::workspace_root().join(match name {
                    _ if name.starts_with("chat-") => "tests/ui/chat-reply.sh",
                    _ if name.starts_with("template-") => "tests/ui/template.sh",
                    "brand-proposal" => "tests/ui/brand-chat.sh",
                    "dna-proposal" => "tests/ui/dna-chat.sh",
                    _ if generation_chat => "tests/ui/generation.sh",
                    _ => "tests/ui/dna-agent.sh",
                }),
                &stub,
            )?;
            fs::set_permissions(&stub, fs::Permissions::from_mode(0o700))?;
            // CLI replies arrive in wall time. Virtual frames can reach the
            // next tap before the child process has even started on CI.
            command
                .arg("--realtime")
                .env("EMOTION_STUDIO_AGENTS", agents);
        }
        #[cfg(not(unix))]
        bail!("The offline agent fixture needs a POSIX shell");
    }
    if name == "sign-in-offline" {
        // Nothing listens on port 1. The refusal comes from another thread, in wall time.
        command
            .arg("--realtime")
            .env("EMOTION_STUDIO_API", "http://127.0.0.1:1");
    }
    if name.starts_with("font-") {
        // Fonts arrive from another thread, in wall time.
        command
            .arg("--realtime")
            .env("EMOTION_TEST_FONTS", home.path().join("fonts"));
        if name != "font-offline-small" {
            seed_fonts(&home.path().join("fonts"))?;
        }
    }
    if name.starts_with("template-") {
        // Templates are read, tried and drawn off the main thread, in wall time.
        command.arg("--realtime");
    }
    let mut child = command
        .env("HOME", home.path())
        .env("LOCALAPPDATA", home.path())
        .env("XDG_DATA_HOME", home.path())
        .env("EMOTION_STUDIO_LIBRARY", home.path().join("projects"))
        .env("RUNE_PREFS_DIR", home.path().join("prefs"))
        .arg("--script")
        .arg(script)
        .arg("--snap")
        .arg(&snap)
        .arg("--tree")
        .arg(&tree)
        .args([
            "--scale",
            "1",
            "--size",
            &format!("{w}x{h}"),
            "--at",
            &(0.2 + steps.len() as f64 * 0.35 + extra).to_string(),
        ])
        .stderr(fs::File::create(dir.join("rune.log"))?)
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "Rune failed: see {}", dir.display());
            break;
        }
        if start.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            child.wait()?;
            bail!("Rune timed out");
        }
        thread::sleep(Duration::from_millis(50));
    }
    let doc: Value = serde_json::from_slice(&fs::read(tree)?)?;
    let nodes = doc["elements"].as_array().context("missing tree")?;
    let find = |key: &str| nodes.iter().find(|x| x["key"] == key);
    // What fades out may still be there for a few frames.
    let gone = |key: &str| find(key).is_none_or(|n| n["opacity"].as_f64().is_some_and(|o| o < 0.1));
    let rect = |key: &str| -> Result<[f64; 4]> {
        let node = find(key).with_context(|| format!("missing {key}"))?;
        let r @ [x, y, a, b] = serde_json::from_value(node["rect"].clone())?;
        ensure!(
            x >= 0.
                && y >= 0.
                && a > 0.
                && b > 0.
                && x + a <= w as f64 + 0.1
                && y + b <= h as f64 + 0.1
                && node["opacity"] != 0.0,
            "{key} inaccessible {r:?}"
        );
        Ok(r)
    };
    let focused = |label: &str, text: &str| {
        nodes
            .iter()
            .any(|x| x["label"] == label && x["focused"] == true && x["text"] == text)
    };
    if matches!(name, "desktop" | "narrow" | "chat-reply") {
        ensure!(find("always-allow").is_some_and(|n| {
            n["role"] == "switch" && n["label"] == "Always allow" && n["focusable"] == true
        }));
        let [left, top, width, _] = rect("Chat")?;
        let mut end = left;
        for key in ["always-allow", "chats", "new-chat", "fold-Chat"] {
            if matches!(key, "chats" | "new-chat") && name != "chat-reply" {
                continue;
            }
            let [x, y, w, h] = rect(key)?;
            // Rune rounds positions and widths independently to hundredths of a point.
            ensure!(
                x + 0.02 >= end && x + w <= left + width && y >= top && y + h <= rect("chat")?[1],
                "Clipped or overlapping Chat action {key}"
            );
            end = x + w;
        }
    }
    if matches!(
        name,
        "generation-manual"
            | "generation-failed"
            | "generation-recover"
            | "generation-reattach"
            | "generation-speech"
    ) {
        rect("gen-again")?;
        ensure!(find("gen-again").is_some_and(|n| n["label"] == "New request"));
        ensure!(gone("gen-create") && !nodes.iter().any(|n| n["label"] == "Submitted"));
    }
    // Confirming a send once or allowing future sends must leave native edit checks intact.
    if matches!(
        name,
        "chat-permission-small" | "chat-retry" | "chat-confirm-once-small"
    ) {
        let modes = fs::read_to_string(home.path().join("permission-modes"))?;
        ensure!(
            modes.lines().eq(["acceptEdits"]),
            "expected one Claude launch in acceptEdits mode, got {modes:?}"
        );
    }
    match name {
        _ if name.starts_with("template-") => templates::check(name, nodes, home.path(), rect)?,
        _ if name.starts_with("desk-") => {
            let says = |key: &str, words: &str| {
                nodes
                    .iter()
                    .any(|n| n["key"] == key && n["role"] == "status" && n["label"] == words)
            };
            // The other project has its own empty chat.
            ensure!(!nodes.iter().any(|n| n["key"] == "question-body-0"));
            match name {
                "desk-sidebar" | "desk-projects-small" => {
                    ensure!(says("status", "The agent is waiting for you"));
                    rect("elsewhere")?;
                    rect("status")?;
                }
                "desk-asking-small" => {
                    rect("elsewhere")?;
                    ensure!(says(
                        "elsewhere",
                        "The agent is waiting for you in another project"
                    ));
                }
                _ => {
                    rect("stop-and-quit")?;
                    rect("keep-working")?;
                    ensure!(nodes.iter().any(|n| {
                        n["text"]
                            .as_str()
                            .is_some_and(|t| t.starts_with("An agent is working in “"))
                    }));
                }
            }
        }
        "generation-no-speech" => {
            rect("attachment-0")?;
            ensure!(gone("speech-source"));
        }
        "generation-speech-tool" => {
            rect("speech-voice")?;
            ensure!(
                find("gen-create").is_some_and(|n| n["label"] == "Generate for 320,000 credits")
            );
            ensure!(focused("Generation prompt", "Read this sentence."));
        }
        "generation-failed" => {
            ensure!(nodes.iter().any(
                |n| n["text"] == "Generation failed. 80,000 credits charged, 240,000 released."
            ));
            ensure!(gone("manual-media"));
        }
        "generation-input" => {
            for (id, label) in [
                ("gen-scope-0", "Preview"),
                ("gen-role-0", "First frame"),
                ("gen-preview-0", "Preview file"),
                ("gen-back", "Back to chat"),
            ] {
                rect(id)?;
                ensure!(
                    find(id).is_some_and(|n| n["label"] == label),
                    "Missing {label}"
                );
            }
            ensure!(find("gen-sound-0").is_none());
        }
        "update-sketch" => {
            rect("update-install")?;
            rect("update-notice-message")?;
        }
        "update-ready" => {
            for key in [
                "settings-About",
                "update-install",
                "update-notes",
                "update-automatic",
            ] {
                rect(key)?;
            }
            ensure!(gone("export"));
        }
        "update-downloading" => {
            rect("update-cancel")?;
            rect("update-progress")?;
            ensure!(find("update-cancel").is_some_and(|node| node["focused"] == true));
            ensure!(gone("update-install"));
        }
        "update-failed" => {
            rect("update-check")?;
            rect("update-error")?;
            ensure!(gone("update-install"));
        }
        "update-current" => {
            rect("update-check")?;
            rect("update-automatic")?;
            ensure!(gone("update-install"));
        }
        "billing-signed-out" => {
            rect("settings-Billing")?;
            rect("billing-sign-in")?;
            for plan in ["Free", "Pro"] {
                ensure!(
                    nodes.iter().any(|n| n["text"] == plan),
                    "Missing signed-out plan option {plan}"
                );
            }
            ensure!(gone("wallet-checkout") && gone("top-up-usd") && gone("wallet-history"));
        }
        "billing-free" | "billing-keyboard" | "billing-sandbox" => {
            let sandbox = nodes.iter().any(|n| {
                n["text"]
                    .as_str()
                    .is_some_and(|s| s.contains("Polar Sandbox"))
            });
            ensure!(
                sandbox == (name == "billing-sandbox"),
                "Incorrect billing environment indicator"
            );
            rect("settings-Billing")?;
            rect("wallet-checkout")?;
            ensure!(
                find("wallet-checkout")
                    .is_some_and(|n| n["label"] == "Upgrade to Pro" && n["disabled"] != true)
            );
            ensure!(gone("top-up-usd"));
            ensure!(nodes.iter().any(|n| n["text"] == "0 credits available"));
            for value in ["$9.99", "2,800,000"] {
                ensure!(
                    nodes
                        .iter()
                        .any(|n| n["text"].as_str().is_some_and(|t| t.contains(value))),
                    "Missing Pro offer value {value}"
                );
            }
        }
        "billing-pro" | "billing-custom" | "billing-invalid" => {
            let [_, top, _, height] = rect("settings-Billing")?;
            for key in ["top-up-usd", "wallet-checkout"] {
                let [_, y, _, h] = rect(key)?;
                ensure!(y >= top && y + h <= top + height + 0.1, "Clipped {key}");
            }
            let invalid = name == "billing-invalid";
            let amount = match name {
                "billing-custom" => "7",
                "billing-invalid" => "101",
                _ => "5",
            };
            ensure!(
                nodes.iter().any(|n| n["label"] == "Amount in US dollars"
                    && n["text"] == amount
                    && (name == "billing-pro" || n["focused"] == true)),
                "Expected USD input {amount} and retained focus after editing"
            );
            ensure!(
                find("wallet-checkout").is_some_and(
                    |n| n["label"] == "Buy credits" && (n["disabled"] == true) == invalid
                )
            );
            let expected = match name {
                "billing-invalid" => "Enter $5 to $100.",
                "billing-custom" => "1,400,000 credits",
                _ => "1,000,000 credits",
            };
            ensure!(
                nodes
                    .iter()
                    .any(|n| n["text"].as_str().is_some_and(|t| t.contains(expected))),
                "Missing amount feedback {expected}"
            );
        }
        "generation-balance" => {
            let [_, top, _, h] = rect("settings-Billing")?;
            let [_, y, _, height] = rect("wallet-history")?;
            ensure!(
                y >= top && y + height <= top + h,
                "Ledger was clipped after scrolling"
            );
            ensure!(find("wallet-refresh").is_some());
            ensure!(nodes.iter().any(|n| n["text"] == "0 credits available"));
            for reason in ["Hold", "Settlement"] {
                ensure!(
                    nodes
                        .iter()
                        .any(|n| n["text"].as_str().is_some_and(|text| text.contains(reason))),
                    "Missing {reason} after delivery"
                );
            }
        }
        "generation-wallet" => {
            rect("settings-Billing")?;
            rect("wallet-refresh")?;
            ensure!(gone("wallet-checkout"));
            ensure!(
                nodes
                    .iter()
                    .any(|n| n["text"] == "Purchases are currently unavailable.")
            );
            ensure!(
                nodes
                    .iter()
                    .any(|n| n["text"] == "320,000 credits available")
            );
        }
        "generation-recharge" => {
            rect("settings-Billing")?;
            rect("wallet-refresh")?;
            ensure!(
                nodes
                    .iter()
                    .any(|n| n["text"] == "200,000 credits available")
            );
            ensure!(gone("wallet-checkout") && gone("checkout-resume"));
        }
        "generation-wide" | "generation-quote" => {
            let [_, y, _, height] = rect("gen-policy")?;
            ensure!(y + height <= rect("gen-create")?[1]);
            ensure!(
                find("gen-create").is_some_and(|n| n["label"] == "Generate for 320,000 credits")
            );
            ensure!(focused("Generation prompt", "Waves in the evening"));
        }
        "generation-short" => {
            let [_, top, _, h] = rect("generation-scroll")?;
            let [_, y, _, height] = rect("gen-recharge")?;
            ensure!(y >= top && y + height <= top + h + 0.1);
            ensure!(
                nodes.iter().any(|n| n["text"]
                    == "Needs 320,000 credits. You have 200,000 and need 120,000 more.")
            );
            ensure!(
                nodes
                    .iter()
                    .any(|n| n["label"] == "Generation prompt"
                        && n["text"] == "Waves in the evening")
            );
        }
        "generation-manual"
        | "generation-chat"
        | "generation-retry"
        | "generation-speech"
        | "generation-recover"
        | "generation-reattach"
        | "generation-quoted"
        | "generation-mismatch" => {
            let file = fs::read_dir(home.path().join("projects"))?
                .flatten()
                .map(|entry| entry.path().join("project.json"))
                .find(|file| file.is_file())
                .context("Missing Demo project")?;
            let project: Value = serde_json::from_slice(&fs::read(file)?)?;
            let assets = project["assets"]
                .as_array()
                .context("Missing generated media")?;
            ensure!(
                assets.len() == 1 && project["duration"] == 300,
                "Expected one asset and original duration"
            );
            if !generation_chat {
                if name == "generation-speech" {
                    ensure!(
                        assets[0]["file"]
                            .as_str()
                            .is_some_and(|s| s.ends_with(".wav"))
                    );
                }
                rect("manual-media")?;
                rect("gen-again")?;
                ensure!(
                    nodes.iter().any(
                        |n| n["text"] == "Saved to Media. 320,000 credits charged, 0 released."
                    )
                );
            } else {
                let read = |file: &str| -> Result<Value> {
                    Ok(serde_json::from_slice(
                        &fs::read(home.path().join(file))
                            .with_context(|| format!("Missing {file}"))?,
                    )?)
                };
                let original = read("original")?;
                let replay = read("replay")?;
                let imported = read("imported")?;
                let result = read("result")?;
                ensure!(result["outputs"][0]["media"] == assets[0]["id"]);
                ensure!(
                    original["clips"] == imported["clips"] && project == imported,
                    "Undo did not keep generated media"
                );
                ensure!(replay["operation"] == result["operation"]);
                if name != "generation-chat" {
                    if name == "generation-retry" {
                        ensure!(read("first")?["operation"] == replay["operation"]);
                    }
                    if name == "generation-mismatch" {
                        ensure!(
                            assets[0]["file"]
                                .as_str()
                                .is_some_and(|s| s.ends_with(".mp4"))
                        );
                    }
                    ensure!(
                        read("denied")? == imported,
                        "Generation-only request modified the timeline"
                    );
                } else {
                    ensure!(
                        assets[0]["file"]
                            .as_str()
                            .is_some_and(|s| s.ends_with(".mp4"))
                    );
                    ensure!(
                        start.elapsed() >= Duration::from_secs(16),
                        "Long video finished before the bridge timeout"
                    );
                    ensure!(
                        fs::read_to_string(home.path().join("write-failure"))?
                            .contains("Could not save the edit")
                    );
                    let inserted = read("inserted")?;
                    let clips = inserted["clips"].as_array().context("No inserted clip")?;
                    ensure!(
                        clips.len() == original["clips"].as_array().context("No clips")?.len() + 1
                    );
                    ensure!(clips.iter().any(|c| {
                        c["start"] == 360
                            && c.to_string()
                                .contains(assets[0]["id"].as_str().unwrap_or("missing"))
                    }));
                }
            }
        }
        "desktop" | "narrow" => {
            for row in [["Chat", "preview", "Media"], ["agent", "model", "send"]] {
                let mut end = 0.;
                for k in row {
                    let [x, _, a, _] = rect(k)?;
                    ensure!(x >= end, "{k} overlaps its neighbour");
                    end = x + a;
                }
            }
            let [_, y, _, height] = rect("stage")?;
            ensure!(
                y + height <= rect("timeline-panel")?[1],
                "stage overlaps timeline"
            );
            if name == "narrow" {
                ensure!(find("fold-projects").is_some_and(|x| x["label"] == "Open projects"));
            }
        }
        "scroll" => {
            let [_, top, _, height] = rect("chat-options")?;
            let [_, y, _, h] = rect("suggestion-12")?;
            ensure!(
                y >= top && y + h <= top + height + 0.1,
                "last ability clipped after scroll"
            );
        }
        "home" => {
            rect("blank")?;
            rect("home-dna")?;
            ensure!(focused("What to make", ""));
        }
        "brand-command-menu" => {
            rect("brand-compare-1")?;
            rect("brand-version-1")?;
        }
        "brand-remove" => {
            ensure!(find("brand-edit-0").is_none());
            rect("brand-add")?;
            rect("brand-use")?;
            let dir = home.path().join("projects/.brand-kits/may");
            let load = |file: &str| -> Result<Value> {
                Ok(serde_json::from_slice(&fs::read(dir.join(file))?)?)
            };
            ensure!(load("head.json")?["kit"]["items"] == json!([]));
            ensure!(load("v1.json")?["kit"]["items"][0]["id"] == "sunset");
        }
        "brand-form" => {
            ensure!(gone("update-notice"));
            rect("brand-save")?;
            ensure!(focused("Protected spelling", "BrandName"));
            for group in [&[0, 1, 2][..], &[3, 4, 5, 6], &[7, 8], &[10]] {
                let mut end = 0.;
                for i in group {
                    let [x, _, width, _] = rect(&format!("brand-field-{i}"))?;
                    ensure!(x >= end, "overlapping field {i}");
                    end = x + width;
                }
            }
        }
        "brand-update" => {
            ensure!(nodes.iter().any(|n| {
                n["text"]
                    .as_str()
                    .is_some_and(|s| s.contains("#336699") && s.contains("Vietnam"))
            }));
            ensure!(nodes.iter().any(|n| n["text"] == "Variant from v2"));
            rect("brand-use")?;
        }
        "brand-sources" => {
            rect("brand-source-video")?;
            rect("brand-source-pdf")?;
            rect("brand-source-fetch")?;
            ensure!(focused("Public website", "https://example.com"));
        }
        "brand-recovery" => {
            rect("brand-revert")?;
            ensure!(nodes.iter().any(|e| e["text"] == "0 item changes"));
        }
        "brand-variant" => {
            ensure!(nodes.iter().any(|e| e["text"] == "Already up to date."));
        }
        "brand-author" => {
            rect("brand-check")?;
            rect("brand-pin")?;
            for value in ["Mây", "Caption", "v1"] {
                ensure!(nodes.iter().any(|e| e["text"] == value), "missing {value}");
            }
        }
        "brand-exception" => {
            ensure!(find("brand-row-0").is_some_and(|n| n["disabled"] == true));
            ensure!(nodes.iter().any(|n| n["text"] == "1 / 2 selected"));
            rect("brand-keep-0")?;
        }
        "brand-preview" => {
            for key in ["brand-preview", "brand-apply"] {
                rect(key)?;
            }
            for title in ["Before", "After"] {
                ensure!(
                    nodes.iter().any(|n| n["text"] == title),
                    "missing {title} frame"
                );
            }
        }
        "chat-copy" => {
            let words = "The subtitle at 0:05.3 says Trà đá.";
            ensure!(
                nodes
                    .iter()
                    .any(|n| n["label"] == "Chat message" && n["text"] == words),
                "the selected words were not copied"
            );
        }
        "chat-setup-small" | "chat-setup-details-small" => {
            let open = name == "chat-setup-details-small";
            let [_, top, _, height] = rect("setup-codex-trigger")?;
            ensure!(
                nodes.iter().any(|n| n["text"]
                    .as_str()
                    .is_some_and(|t| t.contains("npm install")))
                    == open,
                "setup commands should appear only on request"
            );
            ensure!(gone("copy-command-codex") != open);
            if open {
                let [_, tip, _, _] = rect("setup-tip-codex")?;
                ensure!(tip >= top + height + 4., "setup text touches focus ring");
                rect("copy-command-codex")?;
            }
        }
        "chat-permissions-small" => {
            let [_, top, _, height] = rect("settings-Agents")?;
            let [_, y, _, h] = rect("project-trust")?;
            ensure!(y >= top && y + h <= top + height, "approval switch clipped");
            ensure!(find("project-trust").is_some_and(|n| {
                n["role"] == "switch"
                    && n["label"] == "Always allow"
                    && n["focusable"] == true
                    && n["focused"] == true
            }));
            ensure!(
                nodes.iter().filter(|n| n["role"] == "switch").count() == 1,
                "expected one project setting shared by all agents"
            );
        }
        "chat-confirm-once-small"
        | "chat-allow-small"
        | "chat-permission-small"
        | "chat-permission-command-small"
        | "chat-permission-details-small" => {
            let sent = fs::read_to_string(home.path().join("requests"))?;
            let turns: Vec<_> = sent.lines().collect();
            if name == "chat-allow-small" {
                ensure!(turns.len() == 2 && turns[0].contains("Rename the subtitle"));
            } else {
                ensure!(turns.len() == 1);
            }
            let command = matches!(
                name,
                "chat-permission-command-small" | "chat-permission-details-small"
            );
            let prompt = if command {
                "Check the workspace"
            } else {
                "Check the opening"
            };
            ensure!(turns.last().is_some_and(|t| t.contains(prompt)));
            ensure!(gone("allow-agent"));
            let [_, y, _, height] = rect("asking")?;
            for id in ["permission-details", "allow", "refuse"] {
                let [_, top, _, h] = rect(id)?;
                ensure!(top >= y && top + h <= y + height);
            }
            ensure!(gone("option-Blue"));
            ensure!(
                !home.path().join("decisions").exists(),
                "opening details answered the request"
            );
            let shows = |words: &str| {
                nodes
                    .iter()
                    .any(|n| n["text"].as_str().is_some_and(|t| t.contains(words)))
            };
            let expanded = steps.contains(&"permission-details");
            ensure!(find("permission-details").is_some_and(|n| n["focusable"] == true));
            if command {
                ensure!(shows("Allow Claude to run a task on your Mac?"));
                ensure!(shows("could change files"));
                ensure!(
                    shows("echo permission-sample") == expanded
                        && shows("studio still 0 && echo permission-sample") == expanded,
                    "unexpected command visibility"
                );
            } else {
                ensure!(
                    shows("Allow Claude to edit “notes.txt”?"),
                    "missing file name"
                );
                ensure!(
                    shows("drafts/opening/notes.txt") == expanded,
                    "unexpected file path visibility"
                );
            }
        }
        "chat-permission-next-small" => {
            let response: Value =
                serde_json::from_slice(&fs::read(home.path().join("decisions"))?)?;
            let reply = &response["response"];
            ensure!(reply["request_id"] == "check-command");
            ensure!(reply["response"]["behavior"] == "allow");
            ensure!(
                reply["response"]["updatedInput"]["command"]
                    == "studio still 0 && echo permission-sample"
            );
            ensure!(find("permission-details").is_some_and(|n| n["label"] == "Show details"));
            ensure!(
                nodes
                    .iter()
                    .any(|n| n["text"] == "Allow Claude to read “story.txt”?")
            );
            ensure!(!nodes.iter().any(|n| {
                n["text"]
                    .as_str()
                    .is_some_and(|s| s.contains("drafts/next/"))
            }));
            rect("allow")?;
            rect("refuse")?;
        }
        "chat-permissionreply-small" => {
            let replies = fs::read_to_string(home.path().join("decisions"))?;
            let responses: Vec<Value> = replies
                .lines()
                .map(serde_json::from_str)
                .collect::<Result<_, _>>()?;
            ensure!(responses.len() == 2 && gone("asking"));
            ensure!(responses[0]["response"]["request_id"] == "check-permission");
            ensure!(responses[0]["response"]["response"]["behavior"] == "deny");
            ensure!(responses[1]["response"]["request_id"] == "pick-color");
            ensure!(
                responses[1]["response"]["response"]["updatedInput"]["answers"]["Which color?"]
                    == "Blue"
            );
        }
        "chat-reply" => {
            for key in ["reply-3/code-0-open", "reply-3/code-1-copy", "undo-turn"] {
                rect(key)?;
            }
            let shows = |words: &str| {
                nodes
                    .iter()
                    .any(|n| n["text"].as_str().is_some_and(|t| t.contains(words)))
            };
            ensure!(shows("Mát lạnh mỗi ngày"), "the wording is out of sight");
            ensure!(!shows("{\"id\""), "code is shown without being asked for");
            let time = find("time").context("missing time")?;
            ensure!(time["text"] == "00:05:10", "Show led to {}", time["text"]);
        }
        "chat-retry" => {
            // The request waits for approval again. Nothing was sent in the meantime.
            for key in ["deny-agent", "allow-agent", "trust-project"] {
                rect(key)?;
            }
            ensure!(find("allow-agent").is_some_and(|n| n["label"] == "Allow once"));
            ensure!(find("trust-project").is_some_and(|n| n["label"] == "Always allow"));
            let sent = fs::read_to_string(home.path().join("requests"))?;
            ensure!(sent.lines().count() == 1, "sent without approval");
        }
        "brand-proposal" | "brand-audit" | "brand-undo" => {
            let projects = home.path().join("projects");
            let saved = fs::read_dir(&projects)?
                .flatten()
                .map(|entry| entry.path().join("project.json"))
                .find(|file| file.is_file())
                .context("missing Demo project")?;
            let project: Value = serde_json::from_slice(&fs::read(saved)?)?;
            let clips = project["clips"].as_array().context("missing clips")?;
            for (id, fill, size, y, start, text) in [
                ("title", "#ffffff", 150., 520, 15, "Emotion Studio"),
                ("subtitle", "#e0e7ff", 96., 560, 160, "Rune + fframes"),
            ] {
                let clip = clips
                    .iter()
                    .find(|c| c["id"] == id)
                    .context("missing text clip")?;
                let content = &clip["content"]["Text"];
                let undone = name == "brand-undo";
                let expected_size = if undone { size } else { 59.4 };
                ensure!(
                    content["fill"] == if undone { fill } else { "#fde123" }
                        && content["size"]
                            .as_f64()
                            .is_some_and(|s| (s - expected_size).abs() < 0.001)
                        && content["x"].as_f64() == Some(960.)
                        && content["y"].as_f64() == Some(f64::from(y))
                        && content["text"] == text
                        && clip["start"] == start
                        && clip["duration"] == 130,
                    "{id} unexpectedly saved as {clip}"
                );
            }
            if name == "brand-proposal" {
                let saved = fs::read_dir(projects.join(".brand-kits"))?
                    .flatten()
                    .map(|entry| entry.path().join("v1.json"))
                    .find(|file| file.is_file())
                    .context("missing published kit")?;
                let kit: Value = serde_json::from_slice(&fs::read(saved)?)?;
                let items = kit["kit"]["items"].as_array().context("missing items")?;
                ensure!(
                    items.len() == 1
                        && items[0]["name"] == "Sunset"
                        && items[0]["group"] == "Coffee"
                );
                let cwd = fs::read_to_string(home.path().join("brand-cwd"))?;
                ensure!(cwd.lines().count() == 1 && !Path::new(cwd.trim()).exists());
                let request = fs::read_to_string(home.path().join("brand-request"))?;
                ensure!(!request.contains("Rune + fframes") && !request.contains("project.json"));
                rect("timeline-undo")?;
            } else if name == "brand-audit" {
                let pins: Value =
                    serde_json::from_slice(&fs::read(projects.join(".brand-kits/pins.json"))?)?;
                ensure!(
                    pins.as_object().is_some_and(|m| m
                        .values()
                        .any(|p| p == &json!({"id":"may","revision":1})))
                );
                ensure!(find("brand-apply").is_some_and(|n| n["disabled"] == true));
                ensure!(
                    nodes
                        .iter()
                        .any(|e| e["text"] == "Text clips matching the selected fields: 2"),
                    "audit did not confirm both clips"
                );
            } else {
                ensure!(find("timeline-redo").is_some_and(|n| n["focusable"] == true));
                ensure!(find("timeline-undo").is_some_and(|n| n["disabled"] == true));
            }
        }
        "post" | "post-undo" => {
            let saved = fs::read_dir(home.path().join("projects"))?
                .flatten()
                .map(|entry| entry.path().join("project.json"))
                .find(|file| file.is_file())
                .context("missing Demo project")?;
            let project: Value = serde_json::from_slice(&fs::read(saved)?)?;
            let undone = name == "post-undo";
            let description = if undone { "" } else { "Mát lạnh" };
            ensure!(
                project["post"] == json!({"title":"Trà đá","description":description}),
                "post unexpectedly saved as {}",
                project["post"]
            );
            for key in ["tab-post", "post-title", "post-description", "copy-both"] {
                rect(key)?;
            }
            if undone {
                let items = doc["popupMenu"]["items"].as_array();
                let redo = items.and_then(|items| items.iter().find(|i| i["id"] == "redo"));
                ensure!(
                    redo.is_some_and(|i| i["enabled"] == true),
                    "the undone description cannot be redone"
                );
            } else {
                let clips = project["clips"].as_array().context("missing clips")?;
                let titles = clips
                    .iter()
                    .filter(|c| c["content"]["Text"]["text"] == "Emotion Studio");
                ensure!(titles.count() == 1, "typing reached the timeline");
                ensure!(
                    project["groups"].as_array().is_none_or(Vec::is_empty),
                    "typing grouped the clips"
                );
                ensure!(find("copy-both").is_some_and(|n| n["label"] == "Copied"));
            }
        }
        "cover-tab" => {
            for key in ["stage", "seek", "cover-bar", "timeline-panel"] {
                rect(key)?;
            }
            for key in ["preview-draw", "zoom-preview", "transport"] {
                ensure!(gone(key), "{key} is left without a video");
            }
        }
        "post-ask" => {
            rect("attachments")?;
            ensure!(focused("Chat message", ""));
        }
        "cover-save" => {
            rect("preview-notice")?;
            let picture = fs::read(home.path().join("cover.jpg"))?;
            ensure!(picture.starts_with(&[0xff, 0xd8, 0xff]), "not a JPEG");
            let left = fs::read_dir(home.path())?
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with(".emotion-"));
            ensure!(!left, "the export left something behind");
        }
        "cover" | "cover-delete" => {
            let saved = fs::read_dir(home.path().join("projects"))?
                .flatten()
                .map(|entry| entry.path().join("project.json"))
                .find(|file| file.is_file())
                .context("missing Demo project")?;
            let project: Value = serde_json::from_slice(&fs::read(saved)?)?;
            let cover = &project["cover"];
            let layers = cover["layers"].as_array().context("missing cover")?;
            if name == "cover" {
                ensure!(
                    layers.len() == 1 && layers[0]["content"]["Text"]["text"] == "Trà đá",
                    "cover unexpectedly saved as {cover}"
                );
                ensure!(cover["hide_text"] == true && cover["frame"] == 1);
                for key in ["cover-text", "cover-playhead", "delete-layer"] {
                    rect(key)?;
                }
            } else {
                ensure!(layers.is_empty(), "the layer is still there: {cover}");
                ensure!(gone("element-bar"), "nothing is selected any more");
            }
            let clips = project["clips"].as_array().context("missing clips")?;
            ensure!(
                clips
                    .iter()
                    .any(|c| c["content"]["Text"]["text"] == "Emotion Studio"),
                "the cover changed the video"
            );
        }
        "video-tab" => {
            rect("stage")?;
            rect("transport")?;
            ensure!(gone("cover-bar"), "a tool left the cover on screen");
        }
        "dna-agent" => {
            let read = |file: &str| -> Result<Value> {
                Ok(serde_json::from_slice(&fs::read(home.path().join(file))?)?)
            };
            let original = read("original")?;
            ensure!(original != read("edited")?, "simulated edit did not run");
            ensure!(
                original == read("undone")?,
                "undo did not restore the saved clip"
            );
            let sent = fs::read_to_string(home.path().join("requests"))?;
            let turns: Vec<_> = sent.lines().collect();
            ensure!(
                turns.len() == 2
                    && turns[0].contains("Show thickness")
                    && turns[1].contains("Next request")
            );
            for private in [
                "Creative DNA",
                "secret sauce",
                "Color the scene",
                "Show thickness",
            ] {
                ensure!(
                    !turns[1].contains(private),
                    "first style leaked into the next turn"
                );
            }
        }
        "dna-duplicate" => {
            let root = home.path().join("projects/.creative-dna");
            let files = fs::read_dir(root)?
                .flatten()
                .map(|e| e.path())
                .filter(|d| d.join("head.json").is_file() && !d.ends_with("kitchen"))
                .collect::<Vec<_>>();
            ensure!(files.len() == 1, "Canceled duplicate left a profile");
            let copy: Value = serde_json::from_slice(&fs::read(files[0].join("v1.json"))?)?;
            ensure!(
                copy["name"] == "Bếp · Copy"
                    && copy["groups"][0]["rules"][0]["instruction"] == "Show thickness"
            );
            rect("open-kitchen")?;
        }
        "dna-scroll" => {
            rect("dna-learn")?;
            ensure!(nodes.iter().any(|e| e["text"] == "Turn off suggestions"));
        }
        "dna-starter" => {
            rect("dna-send")?;
            ensure!(nodes.iter().any(|e| {
                e["label"] == "Creative DNA message"
                    && e["focused"] == true
                    && e["text"]
                        .as_str()
                        .is_some_and(|text| text.contains("conflicts"))
            }));
            ensure!(find("dna-allow").is_none());
        }
        "dna-cancel" | "dna-delete" => {
            rect("new-dna")?;
            let root = home.path().join("projects/.creative-dna");
            ensure!(
                !root.exists()
                    || !fs::read_dir(root)?
                        .flatten()
                        .any(|e| e.path().join("head.json").is_file()),
                "Profile still present"
            );
        }
        "dna-manage" | "dna-briefs" | "dna-notes" | "dna-rules" => {
            let dir = home.path().join("projects/.creative-dna/kitchen");
            let read = |file: &str| -> Result<Value> {
                Ok(serde_json::from_slice(
                    &fs::read(dir.join(file)).with_context(|| format!("Missing {file}"))?,
                )?)
            };
            let original = read("v1.json")?;
            ensure!(
                original["groups"][0]["name"] == "Cooking"
                    && original["briefs"].is_null()
                    && original["description"].is_null()
            );
            match name {
                "dna-notes" => {
                    let items = read("sources.json")?;
                    ensure!(
                        items.as_array().unwrap().len() == 1
                            && items[0]["instruction"] == "Keep this"
                            && items[0]["source"] == "Sample"
                    );
                    rect("dna-edit-source-0")?;
                    ensure!(read("head.json")?["draft"] == 1);
                }
                "dna-manage" => {
                    let p = read("v2.json")?;
                    ensure!(
                        p["description"] == "Recipe videos"
                            && p["archived"] != true
                            && p["draft"].as_u64().unwrap() >= 4
                    );
                }
                "dna-briefs" => {
                    ensure!(
                        nodes
                            .iter()
                            .any(|x| x["text"].as_str().is_some_and(|s| s.contains("unsaved"))),
                        "Removing a saved case lost the unsaved trial"
                    );
                    rect("dna-last-run")?;
                    let saved = read("v2.json")?;
                    ensure!(saved["briefs"][0].as_str().is_some_and(|v| v.contains('x')));
                    ensure!(
                        read("v3.json")?["briefs"]
                            .as_array()
                            .is_none_or(Vec::is_empty)
                    );
                }
                _ => {
                    let edited = read("v2.json")?;
                    ensure!(
                        edited["groups"][0]["name"] != "Cooking"
                            && edited["groups"][0]["rules"][0]["priority"] == "must"
                    );
                    ensure!(
                        read("v3.json")?["groups"][0]["rules"]
                            .as_array()
                            .is_none_or(Vec::is_empty)
                    );
                    ensure!(
                        read("v4.json")?["groups"]
                            .as_array()
                            .is_none_or(Vec::is_empty)
                    );
                }
            }
        }
        "dna-variants" => {
            let dishes = ["sauce", "bread", "cake"];
            for (style, target) in ["Bếp", "Japan", "Vietnam"].into_iter().zip(dishes) {
                for dish in dishes {
                    let count = usize::from(dish == target);
                    let text = format!("{style} · {count} matched · dish={dish}");
                    ensure!(nodes.iter().any(|e| e["text"] == text), "missing {text}");
                }
            }
        }
        "dna-lesson" => {
            ensure!(nodes.iter().any(|e| e["text"] == "Compose for 9:16."));
            ensure!(nodes.iter().any(|e| e["text"] == "Turn off suggestions"));
            let dir = home.path().join("projects/.creative-dna/kitchen");
            let sources: Vec<Value> = serde_json::from_slice(&fs::read(dir.join("sources.json"))?)?;
            ensure!(
                sources.len() == 1
                    && sources[0]["key"] == "aspect"
                    && sources[0]["value"] == "9:16"
            );
            let head: Value = serde_json::from_slice(&fs::read(dir.join("head.json"))?)?;
            // Opting in saves a new draft. The lesson itself remains a source.
            ensure!(head["summary"]["revision"] == 1);
            let draft = dir.join(format!("draft-{}.json", head["draft"]));
            let draft: Value = serde_json::from_slice(&fs::read(draft)?)?;
            ensure!(draft["learning"] == true);
            ensure!(!draft["groups"].to_string().contains("9:16"));
            ensure!(draft["groups"][0]["rules"][0]["instruction"] == "Show thickness");
            ensure!(!fs::read_to_string(dir.join("v1.json"))?.contains("9:16"));
        }
        "dna-author" | "dna-sources" | "dna-proposal" => {
            rect("dna-publish")?;
            let root = home.path().join("projects/.creative-dna");
            let saved = fs::read_dir(root)?
                .flatten()
                .map(|e| e.path().join("v1.json"))
                .find(|file| file.is_file())
                .context("missing published v1")?;
            let profile: Value = serde_json::from_slice(&fs::read(saved)?)?;
            let group = &profile["groups"][0];
            let rule = &group["rules"][0];
            if name == "dna-author" {
                ensure!(group["name"] == "料理 · Bếp · مطبخ");
                ensure!(rule["when"][0]["value"] == "sauce");
                ensure!(profile["briefs"][0] == "dish=sauce");
                rect("dna-retest")?;
                ensure!(
                    nodes
                        .iter()
                        .any(|e| e["text"] == "Applies · Show thickness")
                );
            } else {
                rect("edit-0-0")?;
                if name == "dna-sources" {
                    ensure!(
                        rule["key"] == "aspect"
                            && rule["source"]
                                .as_str()
                                .is_some_and(|s| s.contains("frames"))
                    );
                } else {
                    ensure!(rule["when"][0]["value"] == "sauce");
                    let cwd = fs::read_to_string(home.path().join("dna-requests"))?;
                    ensure!(
                        cwd.lines().count() == 1 && !Path::new(cwd.trim()).exists(),
                        "a single disposable working folder is required"
                    );
                }
            }
        }
        "dna-style" | "dna-pin" => {
            rect("dna-chip")?;
            rect("composer")?;
            rect("send")?;
            let pins = home.path().join("projects/.creative-dna/pins.json");
            if name == "dna-pin" {
                let pins: Value = serde_json::from_slice(&fs::read(pins)?)?;
                ensure!(pins.as_object().is_some_and(|m| {
                    m.values().any(|pin| {
                        pin["pin"] == json!({"id":"kitchen","revision":1})
                            && pin["labels"] == "dish=sauce"
                    })
                }));
            } else {
                ensure!(!pins.exists() && focused("Chat message", ""));
            }
        }
        "search" => {
            rect("command-0")?;
            ensure!(focused("Find a project or run a command", ""));
        }
        "settings" => {
            rect("nav-Voice")?;
            ensure!(find("header-title").is_some_and(|x| x["text"] == "Settings"));
        }
        "typing" => {
            rect("setting-result-0")?;
            ensure!(focused("Search settings", "voice"));
        }
        "sign-in-offline" => {
            rect("account-toast")?;
            ensure!(find("account-toast").is_some_and(|x| x["role"] == "alert"));
            ensure!(find("account").is_some_and(|x| x["label"] == "Sign in"));
        }
        "chat" | "workflow" | "reference" => {
            let (title, text) = match name {
                "chat" => ("Abilities", "#"),
                "reference" => ("Media", "@"),
                _ => ("Commands", "/"),
            };
            rect("chat-options")?;
            ensure!(
                find("chat-options").is_some_and(|x| x["label"] == title)
                    && focused("Chat message", text)
            );
        }
        "escape" => ensure!(focused("Chat message", "#") && find("chat-options").is_none()),
        "catalog" => {
            rect("insert-clean")?;
        }
        "focus" => {
            rect("stage")?;
            rect("Chat")?;
            ensure!(find("Media").is_none() && find("timeline-panel").is_none());
        }
        "chat-files"
        | "chat-files-focus"
        | "chat-files-document"
        | "chat-files-archive"
        | "chat-files-font" => {
            let file = match name {
                "chat-files-archive" => ARCHIVE,
                "chat-files-document" => "README.md",
                "chat-files-font" => "Inter-Medium.ttf",
                _ => "mark.png",
            };
            let saved = saved_project(home.path())?;
            let asset = saved["assets"]
                .as_array()
                .and_then(|assets| assets.iter().find(|a| a["name"] == file))
                .context("the file is not in the project")?;
            let on_timeline = saved["clips"]
                .as_array()
                .context("missing clips")?
                .iter()
                .any(|clip| {
                    clip.to_string()
                        .contains(asset["id"].as_str().unwrap_or("?"))
                });
            if name == "chat-files-font" {
                let hash = asset["file"]
                    .as_str()
                    .and_then(|f| f.strip_prefix("brand-")?.strip_suffix(".font"))
                    .context("the font has another name than text looks for")?;
                let clips = saved["clips"].as_array().context("missing clips")?;
                let mut words = clips.iter().filter_map(|c| c["content"].get("Text"));
                ensure!(
                    words.clone().count() > 0 && words.all(|text| text["font"] == hash),
                    "the selected text is not in the font"
                );
                ensure!(find("attachments").is_none(), "it went to the message too");
            } else if name != "chat-files-focus" {
                rect("attachments")?;
                ensure!(!on_timeline, "a file for the message became a clip");
            } else {
                ensure!(on_timeline, "a file dropped on the preview is not a clip");
                ensure!(find("attachments").is_none(), "it went to the message too");
            }
        }
        "font-list-small" => {
            for key in ["font-query", "font-place", "font-kind", "font-language"] {
                rect(key)?;
            }
            rect("use-font")?;
            ensure!(focused("Search fonts", "handwriting vietnamese"));
            let [_, top, _, height] = rect("fonts")?;
            let [_, y, _, h] = rect("font-2")?;
            ensure!(y >= top && y + h <= top + height, "the marked font is cut");
            let fill = |key| find(key).map(|n| &n["fill"]);
            ensure!(
                fill("font-2") != fill("font-1"),
                "nothing shows the marked font"
            );
        }
        "font-offline-small" => {
            rect("use-font")?;
            rect("font-note")?;
            ensure!(
                find("font-note").is_some_and(|n| {
                    n["text"]
                        .as_str()
                        .is_some_and(|t| t.starts_with("Couldn’t reach Google Fonts"))
                }),
                "nothing says why the font is not there"
            );
            ensure!(!saved_project(home.path())?.to_string().contains(".font"));
        }
        "font-text-small" => {
            ensure!(gone("font-picker"), "the list is still open");
            let saved = saved_project(home.path())?;
            let assets = saved["assets"].as_array().context("missing assets")?;
            let hash = assets
                .iter()
                .find_map(|a| {
                    a["file"]
                        .as_str()?
                        .strip_prefix("brand-")?
                        .strip_suffix(".font")
                })
                .context("the font is not in the project")?;
            let clips = saved["clips"].as_array().context("missing clips")?;
            let written = clips
                .iter()
                .filter(|c| c["content"]["Text"]["font"] == hash);
            let written: Vec<_> = written.map(|c| &c["id"]).collect();
            ensure!(
                written == ["title"],
                "only the selected text takes the font: {written:?}"
            );
        }
        "font-style-small" => {
            let panel = rect("typography-panel-content")?;
            ensure!(panel[1] >= 0. && panel[1] + panel[3] <= 560., "{panel:?}");
            let saved = saved_project(home.path())?;
            let clips = saved["clips"].as_array().context("missing clips")?;
            let styled: Vec<_> = clips
                .iter()
                .filter_map(|c| c["content"]["Text"].get("style"))
                .collect();
            ensure!(styled.len() == 1, "only the selected text: {styled:?}");
            ensure!(styled[0]["outline"]["color"] == "#ef4444", "{styled:?}");
            let line = styled[0]["line"].as_f64().context("missing line")?;
            ensure!((line - 1.25).abs() < 0.001, "{line}");
            ensure!(styled[0]["width"].as_f64().is_some_and(|w| w > 0.));
        }
        "chat-files-refused" => {
            ensure!(
                nodes.iter().any(|n| {
                    n["text"]
                        .as_str()
                        .is_some_and(|t| t.starts_with(".env is a hidden file"))
                        && n["rect"][0].as_f64().is_some_and(|x| x < 560.)
                }),
                "the chat does not say why the file was refused"
            );
            ensure!(find("attachments").is_none() && find("problem").is_none());
        }
        "forward" | "keyboard" => ensure!(find("time").is_some_and(|x| x["text"] == "00:00:01")),
        "export" => {
            rect("export-dialog-dialog")?;
            ensure!(find("close-export").is_some_and(|x| x["focused"] == true));
        }
        _ if emotion.is_some() => {
            let case = emotion.unwrap();
            if matches!(case, "dnaready" | "brandready") {
                ensure!(
                    nodes
                        .iter()
                        .any(|n| n["text"] == "Emotion" || n["label"] == "Emotion"),
                    "missing automatic choice"
                );
            }
            ensure!(find("agent").is_none_or(|a| a["label"] == "Choose agent · Emotion"));
            if matches!(case, "edit" | "undo" | "lost" | "stop" | "answer") {
                ensure!(find("took-0").is_some_and(|a| {
                    a["text"].as_str().is_some_and(|t| {
                        t.starts_with("Worked for ") || t.starts_with("Edited in ")
                    })
                }));
            }
            if matches!(case, "edit" | "undo") {
                let title = if case == "edit" {
                    "Summer lights"
                } else {
                    "Demo"
                };
                ensure!(find("header-title").is_some_and(|a| a["text"] == title));
            }
            if matches!(case, "edit" | "answer" | "undo") {
                ensure!(gone("retry-0"))
            }
            if matches!(case, "ability" | "abilityundo") {
                let path = fs::read_dir(home.path().join("projects"))?
                    .flatten()
                    .map(|e| e.path().join("project.json"))
                    .find(|p| p.is_file())
                    .context("Demo")?;
                let saved: emotion_project::Project = serde_json::from_slice(&fs::read(path)?)?;
                let before = emotion_project::Project::demo();
                if case == "ability" {
                    ensure!(
                        saved.clips.len() == before.clips.len() + 3,
                        "expected three added clips"
                    );
                } else {
                    ensure!(
                        gone("undo-turn") && saved.clips == before.clips,
                        "one undo must restore all clips"
                    );
                }
            }
            let key = match case {
                "abilityundo" => "took-0",
                "dnaready" => "dna-agent",
                "brandready" => "brand-agent",
                "dnaspent" | "brandspent" => "writing-action",
                "dnanotice" | "brandnotice" => {
                    ensure!(find("writing-notice").is_some_and(|n| {
                        n["text"]
                            .as_str()
                            .is_some_and(|v| v.contains("40,000") && v.contains("AI provider"))
                    }));
                    "writing-notice"
                }
                "dnalength" | "brandlength" => {
                    ensure!(
                        find("writing-failed-charge").is_some_and(|n| n["text"] == "1,240 credits")
                    );
                    "writing-failed-charge"
                }
                "dnaproposal" => "dna-review-cost",
                "brandproposal" => "brand-cost-0",
                "out" | "free" | "low" | "spent" | "disabled" | "paused" | "offline" => {
                    "emotion-action"
                }
                "notice" => {
                    ensure!(gone("trust-project"));
                    let [_, top, _, height] = rect("review-steps")?;
                    let [_, y, _, h] = rect("send-notice")?;
                    ensure!(y >= top && y + h <= top + height, "consent out of sight");
                    ensure!(
                        find("send-notice").is_some_and(|n| n["text"].as_str().is_some_and(
                            |text| text.contains("AI provider") && text.contains("credits")
                        ))
                    );
                    ensure!(
                        nodes
                            .iter()
                            .all(|n| !n["text"].as_str().unwrap_or_default().contains("40,000"))
                    );
                    "allow-agent"
                }
                "images" | "servicecheck" => {
                    for key in [
                        "gen-0-0-check",
                        "review-0",
                        "gen-0-0-recover",
                        "allow-agent",
                    ] {
                        ensure!(gone(key), "Unexpected action {key}");
                    }
                    ensure!(nodes.iter().all(|n| ["text", "label"].iter().all(|field| {
                        !n[*field]
                            .as_str()
                            .unwrap_or_default()
                            .split_whitespace()
                            .any(|value| matches!(value, "320,000" | "1,240" | "40,000"))
                    })));
                    if case == "images" {
                        ensure!(
                            nodes
                                .iter()
                                .any(|n| n["text"] == "Both images are in Media.")
                        );
                        "gen-0-0-media"
                    } else {
                        ensure!(nodes.iter().any(|n| n["text"].as_str().is_some_and(|s| {
                            s.contains("Checking with the service. No action needed.")
                        })));
                        "gen-0-0-status"
                    }
                }
                "ability" | "edit" => "undo-turn",
                "review" => "review-0",
                "showreview" => {
                    rect("later")?;
                    "apply-tools"
                }
                "choices" => {
                    let [_, top, _, h] = rect("question-body-0")?;
                    let [_, y, _, height] = rect("option-Black")?;
                    ensure!(
                        y >= top - 0.5 && y + height <= top + h + 0.5,
                        "Last choice outside scroll area: {y}, {height} in {top}, {h}"
                    );
                    ensure!(rect("done")?[1] >= top + h && rect("field")?[1] > rect("done")?[1]);
                    "option-Black"
                }
                "choose" => {
                    ensure!(gone("asking"));
                    ensure!(nodes.iter().any(|node| {
                        node["text"]
                            .as_str()
                            .is_some_and(|s| s.contains("Black") && s.contains("Dark"))
                    }));
                    "took-0"
                }
                "question" => "option-Blue",
                "stop" | "lost" | "restart" => "continue-0",
                "cut" => "option-Blue",
                "continued" => {
                    ensure!(find("header-title").is_some_and(|n| n["text"] == "Summer lights"));
                    "undo-turn"
                }
                "answer" | "undo" => "took-0",
                "back" => {
                    ensure!(nodes.iter().any(|n| n["text"] == "Rename this project"));
                    "composer"
                }
                _ => "agent",
            };
            rect(key)?;
        }
        _ => bail!("no assertions for {name}"),
    }
    let pixels = decode(&snap, w, h)?;
    if matches!(name, "desktop" | "narrow" | "typing" | "chat") {
        let expected = decode(
            &crate::workspace_root()
                .join("tests/ui")
                .join(format!("{name}.png")),
            w,
            h,
        )?;
        let mut delta = Vec::with_capacity(pixels.len() / 4);
        for (a, b) in pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0)
        {
            delta.push(if a.iter().zip(b).any(|(&x, &y)| x.abs_diff(y) > 32) {
                255
            } else {
                0
            });
        }
        let changed = delta.iter().filter(|&&x| x != 0).count();
        if changed * 100 > delta.len() {
            let mut encoder = png::Encoder::new(fs::File::create(diff)?, w, h);
            encoder.set_color(png::ColorType::Grayscale);
            encoder.write_header()?.write_image_data(&delta)?;
            bail!(
                "{changed} changed pixels exceed 1%, inspect {}",
                dir.display()
            );
        }
    }
    Ok(())
}

fn decode(path: &Path, w: u32, h: u32) -> Result<Vec<u8>> {
    let mut reader =
        png::Decoder::new(std::io::BufReader::new(fs::File::open(path)?)).read_info()?;
    let mut pixels = vec![0; (w * h * 4) as usize];
    let info = reader.next_frame(&mut pixels)?;
    ensure!(
        (info.width, info.height) == (w, h)
            && info.color_type == png::ColorType::Rgba
            && info.bit_depth == png::BitDepth::Eight,
        "unexpected PNG format {}",
        path.display()
    );
    Ok(pixels)
}

#[test]
#[ignore = "requires a freshly built debug Studio"]
fn emotion_chat_windows() {
    let exe = Path::new("../target/debug/emotion-studio");
    let mut failed = vec![];
    let wanted = std::env::var("EMOTION_CASES").ok();
    for &(name, steps) in CASES.iter().filter(|(name, _)| {
        let Some(wanted) = &wanted else {
            return ["emotion-", "chat-", "template-"]
                .iter()
                .any(|kind| name.starts_with(kind));
        };
        // A whole name takes any scenario, the main window's included.
        wanted.split(',').any(|c| {
            *name == c
                || name.starts_with(&format!("emotion-{c}-"))
                || name.starts_with(&format!("chat-{c}"))
                || name.starts_with(&format!("template-{c}-"))
        })
    }) {
        let dir = Path::new("../out/verification/ui").join(name);
        fs::create_dir_all(&dir).unwrap();
        if let Err(error) = check(exe, &dir, name, steps) {
            failed.push(format!("{name}: {error:#}"))
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}
