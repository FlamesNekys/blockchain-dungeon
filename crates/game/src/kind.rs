use crate::Action;

macro_rules! action_kinds {
    ($( $name:ident => $verb:literal ),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum ActionKind {
            $( $name ),+
        }

        impl ActionKind {
            pub const ALL: &[ActionKind] = &[ $( ActionKind::$name ),+ ];

            pub const fn verb(self) -> &'static str {
                match self {
                    $( ActionKind::$name => $verb ),+
                }
            }

            pub fn parse_verb(text: &str) -> Option<ActionKind> {
                match text {
                    $( $verb => Some(ActionKind::$name), )+
                    _ => None,
                }
            }
        }
    };
}

action_kinds! {
    Move => "move",
    Attack => "attack",
    PickUp => "pick",
    UseItem => "use",
    Give => "give",
    Wait => "wait",
}

impl Action {
    #[must_use]
    pub const fn kind(&self) -> ActionKind {
        match self {
            Action::Move(_) => ActionKind::Move,
            Action::Attack { .. } => ActionKind::Attack,
            Action::Give { .. } => ActionKind::Give,
            Action::PickUp => ActionKind::PickUp,
            Action::UseItem { .. } => ActionKind::UseItem,
            Action::Wait => ActionKind::Wait,
        }
    }
}
