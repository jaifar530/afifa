// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-007: the LiveKit server API must be called at `/twirp/livekit.<Service>/<Method>`.
//! livekit-api 0.4.11 percent-encoded that path (`/%2Ftwirp%2F...`), so LiveKit answered
//! 404 and every recording start failed with "error decoding response body". 0.4.12 fixed
//! it; this test keeps a downgrade or a future regression from slipping through.

use livekit_api::services::egress::{EgressListFilter, EgressListOptions};
use maqraa::media::{LivekitClient, LivekitConfig};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn egress_calls_use_the_plain_twirp_path() {
    let server = MockServer::start().await;
    // An empty protobuf body is a valid, empty ListEgressResponse.
    Mock::given(method("POST"))
        .and(path("/twirp/livekit.Egress/ListEgress"))
        .and(header("content-type", "application/protobuf"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "application/protobuf")
                .set_body_bytes(Vec::<u8>::new()),
        )
        .expect(1)
        .mount(&server)
        .await;

    let client = LivekitClient::new(LivekitConfig {
        url: "ws://localhost:7880".into(),
        http_url: server.uri(),
        api_key: "devkey".into(),
        api_secret: "devsecret-devsecret-devsecret-devsecret".into(),
    })
    .expect("client");

    let items = client
        .egress()
        .list_egress(EgressListOptions {
            filter: EgressListFilter::Egress("EG_test".into()),
            active: false,
        })
        .await
        .expect("ListEgress must reach /twirp/livekit.Egress/ListEgress");
    assert!(items.is_empty());
}
