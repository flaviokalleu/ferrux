//! Grupos: IQs de criação, administração, convites e consultas, e leitura
//! das respostas. Formatos de whatsmeow `group.go` @ 6986d87.

mod community;
mod iq;
mod notification;
mod parse;

pub use community::{
    SubGroup, link_group, linked_groups_participants, parse_linked_participants, parse_sub_groups,
    sub_groups, unlink_group,
};
pub use iq::{
    CreateGroup, GROUP_NAMESPACE, INVITE_LINK_PREFIX, NewParticipant, ParticipantChange,
    create_group, group_info, group_iq, group_server, invite_link, join_with_link, joined_groups,
    leave_group, set_announce, set_description, set_locked, set_name, update_participants,
};
pub use notification::{GroupChangeKind, GroupNotification, parse_group_notification};
pub use parse::{
    GroupInfo, IqError, JoinResult, Participant, iq_result, parse_group, parse_invite_link,
    parse_joined_by_link, parse_joined_groups, parse_participant_changes,
};
