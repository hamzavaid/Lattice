//! Access-policy contract for issue #14. See QUALITY.md for verification evidence.
use lattice_core::access::{Access, AccessError};
use std::fs;

#[test]
fn scoped_credentials_cannot_enumerate_or_elevate_and_revocation_is_live() {
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("profile");
    let first = temp.path().join("first project");
    let second = temp.path().join("second project");
    fs::create_dir(&first).unwrap();
    fs::create_dir(&second).unwrap();
    let developer_token = Access::initialize(&profile).unwrap();
    assert!(Access::initialize(&profile).is_err());
    let developer = Access::open(&profile, &developer_token).unwrap();
    let a = developer.register(&[first.clone()]).unwrap();
    let b = developer.register(&[second.clone()]).unwrap();
    let grant_a = developer.grant(std::slice::from_ref(&a.id), false).unwrap();
    let grant_b = developer.grant(std::slice::from_ref(&b.id), true).unwrap();
    let agent_a = Access::open(&profile, &grant_a.token).unwrap();
    let agent_b = Access::open(&profile, &grant_b.token).unwrap();
    assert_eq!(
        agent_a
            .list()
            .unwrap()
            .into_iter()
            .map(|p| p.id)
            .collect::<Vec<_>>(),
        [a.id.clone()]
    );
    assert_eq!(
        agent_b
            .list()
            .unwrap()
            .into_iter()
            .map(|p| p.id)
            .collect::<Vec<_>>(),
        [b.id.clone()]
    );
    assert_eq!(developer.list().unwrap().len(), 2);
    assert!(agent_a.resolve(&first).is_ok());
    let inaccessible = agent_a.resolve(&second).unwrap_err().to_string();
    assert_eq!(
        inaccessible,
        agent_a
            .resolve(&temp.path().join("absent"))
            .unwrap_err()
            .to_string()
    );
    assert!(matches!(
        agent_a.grant(&[b.id], true),
        Err(AccessError::Denied)
    ));
    assert!(matches!(
        agent_a.register(&[second]),
        Err(AccessError::Denied)
    ));
    assert!(matches!(
        agent_a.require_global_read(),
        Err(AccessError::Denied)
    ));
    assert!(agent_b.require_global_read().is_ok());
    developer.revoke(&grant_a.session_id).unwrap();
    assert!(matches!(agent_a.list(), Err(AccessError::Denied)));
    assert!(matches!(agent_a.resolve(&first), Err(AccessError::Denied)));
    assert!(matches!(
        Access::open(&profile, &grant_a.token),
        Err(AccessError::Denied)
    ));
    assert!(agent_b.list().is_ok());
    let audit = serde_json::to_string(&developer.audit().unwrap()).unwrap();
    assert!(audit.contains("denied"));
    assert!(audit.contains("approved"));
    assert!(!audit.contains(&developer_token));
    assert!(!audit.contains(&grant_a.token));
    assert!(!audit.contains(&grant_b.token));
    assert!(!audit.contains("second project"));
}
