//! The component under test, booted over the backends a suite seeds.

use omnia::{Provides, Runtime};
use omnia_test::host::{Backends, Deployment, precompiled};
use omnia_wasi_blobstore::WasiBlobStore;
use omnia_wasi_config::WasiConfig;
use omnia_wasi_docstore::WasiDocStore;
use omnia_wasi_http::WasiHttp;
use omnia_wasi_identity::WasiIdentity;
use omnia_wasi_keyvalue::WasiKeyValue;
use omnia_wasi_messaging::WasiMessaging;
use omnia_wasi_otel::WasiOtel;
use omnia_wasi_sql::WasiSql;
use omnia_wasi_websocket::WasiWebSocket;

include!(concat!(env!("OUT_DIR"), "/gen.rs"));

const _: () = {
    let _ = boot::<Backends>;
};

/// Boots the component under test over `backends`, with every host it imports.
pub async fn boot<B>(backends: B) -> Runtime<B>
where
    B: Provides<WasiBlobStore>
        + Provides<WasiConfig>
        + Provides<WasiDocStore>
        + Provides<WasiHttp>
        + Provides<WasiIdentity>
        + Provides<WasiKeyValue>
        + Provides<WasiMessaging>
        + Provides<WasiOtel>
        + Provides<WasiSql>
        + Provides<WasiWebSocket>,
{
    let guest = precompiled(<guest_const>).expect("guest precompiles");
    Deployment::new()
        .guest("<package>", guest)
        .boot(backends, |deployment| {
            deployment.host::<WasiBlobStore>()?;
            deployment.host::<WasiConfig>()?;
            deployment.host::<WasiDocStore>()?;
            deployment.host::<WasiHttp>()?;
            deployment.host::<WasiIdentity>()?;
            deployment.host::<WasiKeyValue>()?;
            deployment.host::<WasiMessaging>()?;
            deployment.host::<WasiOtel>()?;
            deployment.host::<WasiSql>()?;
            deployment.host::<WasiWebSocket>()?;
            Ok(())
        })
        .await
        .expect("runtime boots")
}
