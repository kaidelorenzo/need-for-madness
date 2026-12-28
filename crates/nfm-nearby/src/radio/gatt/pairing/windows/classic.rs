//! Windows can pair a dual-mode peer on Classic during an LE pairing.
//! A display name (including the advertised room name) is never an identity.
use std::{collections::BTreeSet, io};
use windows::{
    Devices::{
        Bluetooth::BluetoothDevice,
        Enumeration::{DeviceInformation, DeviceInformationKind, DeviceInformationPairing},
    },
    Foundation::IPropertyValue,
    core::{GUID, HSTRING, Interface},
};
use windows_collections::IIterable;

const CONTAINER: &str = "System.Devices.Aep.ContainerId";
const ENDPOINT: DeviceInformationKind = DeviceInformationKind::AssociationEndpoint;

fn properties() -> IIterable<HSTRING> {
    vec![HSTRING::from(CONTAINER)].into()
}

fn container(info: &DeviceInformation) -> windows::core::Result<GUID> {
    info.Properties()?
        .Lookup(&HSTRING::from(CONTAINER))?
        .cast::<IPropertyValue>()?
        .GetGuid()
}

async fn paired() -> windows::core::Result<Vec<DeviceInformation>> {
    let selector = BluetoothDevice::GetDeviceSelectorFromPairingState(true)?;
    let list = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
        &selector,
        &properties(),
        ENDPOINT,
    )?
    .await?;
    (0..list.Size()?).map(|index| list.GetAt(index)).collect()
}

pub(super) struct Snapshot(BTreeSet<String>);

impl Snapshot {
    pub(super) async fn capture() -> io::Result<Self> {
        let mut ids = BTreeSet::new();
        for info in paired().await.map_err(io::Error::other)? {
            ids.insert(
                info.Id()
                    .map_err(io::Error::other)?
                    .to_string()
                    .to_ascii_lowercase(),
            );
        }
        Ok(Self(ids))
    }

    pub(super) async fn companion(
        &self,
        le: &DeviceInformation,
    ) -> io::Result<Option<DeviceInformationPairing>> {
        self.find(le).await.map_err(io::Error::other)
    }

    async fn find(
        &self,
        le: &DeviceInformation,
    ) -> windows::core::Result<Option<DeviceInformationPairing>> {
        // Refresh the endpoint after pairing so its container reflects the
        // identity Windows resolved during authentication.
        let refreshed = DeviceInformation::CreateFromIdAsyncWithKindAndAdditionalProperties(
            &le.Id()?,
            &properties(),
            ENDPOINT,
        )?
        .await?;
        let group = container(&refreshed)?;
        let mut matches = Vec::new();
        for info in paired().await? {
            if same_device(group, container(&info).ok()) {
                matches.push((info.Id()?.to_string(), info));
            }
        }
        self.unique_new(matches)
            .map(|info| info.Pairing())
            .transpose()
    }

    fn unique_new<T>(&self, mut matches: Vec<(String, T)>) -> Option<T> {
        if matches.len() != 1 {
            return None;
        }
        let (id, value) = matches.pop()?;
        (!id.is_empty() && !self.0.contains(&id.to_ascii_lowercase())).then_some(value)
    }
}

fn same_device(le: GUID, classic: Option<GUID>) -> bool {
    le != GUID::zeroed() && classic == Some(le)
}

#[test]
fn matching_requires_a_known_common_device_container() {
    let le = GUID::from_u128(1);
    assert!(same_device(le, Some(le)));
    assert!(!same_device(le, None));
    assert!(!same_device(le, Some(GUID::from_u128(2))));
    assert!(!same_device(GUID::zeroed(), Some(GUID::zeroed())));
}

#[test]
fn only_one_new_classic_endpoint_in_the_same_container_is_eligible() {
    let before = Snapshot(BTreeSet::from(["existing".into()]));
    let candidate = |id: &str| (id.to_owned(), 1);
    assert_eq!(before.unique_new(vec![candidate("new")]), Some(1));
    assert_eq!(before.unique_new(vec![candidate("EXISTING")]), None);
    assert_eq!(before.unique_new(vec![candidate("")]), None);
    assert_eq!(
        before.unique_new(vec![candidate("new"), candidate("other")]),
        None
    );
    assert_eq!(before.unique_new::<u8>(vec![]), None);
}
