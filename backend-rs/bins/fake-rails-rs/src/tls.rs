//! S-SEC-10: rustls listener material for the Fake Rails emulator.
//!
//! When `FAKE_RAILS_TLS_CERT_PATH` and `FAKE_RAILS_TLS_KEY_PATH` are set the listener serves
//! HTTPS with the configured chain. `FAKE_RAILS_TLS_CA_PATH` additionally turns the listener into
//! mTLS: every client must present a certificate signed by that internal CA. Unset paths keep the
//! plain-HTTP behaviour the TypeScript service has, and the production opt-in guard in
//! [`crate::config::Config`] is unchanged.
//!
//! The TLS protocol floor is 1.3 and the ALPN list is pinned to HTTP/1.1, matching the other Rust
//! daemons (`pg-mtls::ALPN_PROTOCOLS`, `deploy/object-storage-daemon`).

#![forbid(unsafe_code)]

use std::io::Cursor;
use std::sync::Arc;

use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::WebPkiClientVerifier;
use rustls::{RootCertStore, ServerConfig};

use crate::config::Config;

/// Builds the optional rustls server configuration for the configured certificate paths.
///
/// # Errors
/// Returns a readable message when only one of the pair is set, a file cannot be read, the PEM
/// contains no certificate/key, or rustls rejects the material.
pub fn server_config(config: &Config) -> Result<Option<ServerConfig>, String> {
    match (&config.tls_cert_path, &config.tls_key_path) {
        (None, None) => {
            if config.tls_ca_path.is_some() {
                return Err(
                    "FAKE_RAILS_TLS_CA_PATH requires FAKE_RAILS_TLS_CERT_PATH and FAKE_RAILS_TLS_KEY_PATH"
                        .to_owned(),
                );
            }
            Ok(None)
        }
        (Some(cert), Some(key)) => {
            let cert_pem = std::fs::read(cert)
                .map_err(|error| format!("cannot read FAKE_RAILS_TLS_CERT_PATH {cert}: {error}"))?;
            let key_pem = std::fs::read(key)
                .map_err(|error| format!("cannot read FAKE_RAILS_TLS_KEY_PATH {key}: {error}"))?;
            let ca_pem = match &config.tls_ca_path {
                Some(path) => Some(std::fs::read(path).map_err(|error| {
                    format!("cannot read FAKE_RAILS_TLS_CA_PATH {path}: {error}")
                })?),
                None => None,
            };
            server_config_from_pem(&cert_pem, &key_pem, ca_pem.as_deref()).map(Some)
        }
        _ => Err(
            "FAKE_RAILS_TLS_CERT_PATH and FAKE_RAILS_TLS_KEY_PATH must be set together".to_owned(),
        ),
    }
}

/// Builds a rustls server configuration from PEM bytes (the file loader above and the tests share
/// this). A `ca_pem` switches the listener to mutual TLS against that trust anchor.
pub fn server_config_from_pem(
    cert_pem: &[u8],
    key_pem: &[u8],
    ca_pem: Option<&[u8]>,
) -> Result<ServerConfig, String> {
    // rustls has no default CryptoProvider when `aws-lc-rs` is disabled (a historical build note); install ring
    // once per process. A second install is harmless and ignored.
    let _ = rustls::crypto::ring::default_provider().install_default();

    let certificates = parse_certificates(cert_pem)?;
    let key = parse_private_key(key_pem)?;
    let builder = ServerConfig::builder_with_protocol_versions(&[&rustls::version::TLS13]);
    let builder = match ca_pem {
        Some(ca_pem) => {
            let mut roots = RootCertStore::empty();
            for certificate in parse_certificates(ca_pem)? {
                roots
                    .add(certificate)
                    .map_err(|error| format!("invalid client CA certificate: {error}"))?;
            }
            let verifier = WebPkiClientVerifier::builder(Arc::new(roots))
                .build()
                .map_err(|error| format!("invalid client certificate verifier: {error}"))?;
            builder.with_client_cert_verifier(verifier)
        }
        None => builder.with_no_client_auth(),
    };
    let mut config = builder
        .with_single_cert(certificates, key)
        .map_err(|error| format!("invalid TLS certificate/key pair: {error}"))?;
    // An empty list makes ntex advertise h2; the ported contract is HTTP/1.1 everywhere.
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(config)
}

fn parse_certificates(pem: &[u8]) -> Result<Vec<CertificateDer<'static>>, String> {
    let certificates: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut Cursor::new(pem))
        .collect::<Result<_, _>>()
        .map_err(|error| format!("invalid certificate PEM: {error}"))?;
    if certificates.is_empty() {
        return Err("the certificate PEM contains no certificates".to_owned());
    }
    Ok(certificates)
}

fn parse_private_key(pem: &[u8]) -> Result<PrivateKeyDer<'static>, String> {
    rustls_pemfile::private_key(&mut Cursor::new(pem))
        .map_err(|error| format!("invalid private key PEM: {error}"))?
        .ok_or_else(|| "the private key PEM contains no key".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CA_PEM: &str = r#"-----BEGIN CERTIFICATE-----
MIIDazCCAlOgAwIBAgIUAnXi0lAVADfaJRo5s7naBcznl/gwDQYJKoZIhvcNAQEL
BQAwPTEbMBkGA1UEAwwSRmFrZSBSYWlscyBUZXN0IENBMR4wHAYDVQQKDBVQYXlt
ZW50IEdhdGV3YXkgVGVzdHMwHhcNMjYxMTMwMTMyODU4WhcNMzYxMTI3MTMyODU4
WjA9MRswGQYDVQQDDBJGYWtlIFJhaWxzIFRlc3QgQ0ExHjAcBgNVBAoMFVBheW1l
bnQgR2F0ZXdheSBUZXN0czCCASIwDQYJKoZIhvcNAQEBBQADggEPADCCAQoCggEB
AL+p4N64Dvg6raeXetxaH2BXqPkeGWks9Osb53YvKoH16BbEn1mPB67jQ3aQF7j1
I0Vp6vvg3O52HM6I0cKIBkIcfN3qqoUnSyF97PtWpglMKTZpFH+N5jnnD6ZqpX9H
xoJsZLZ4oJ4eByzFn6SdbW4eRtZ3MiZ1EJai98o+R+arnT8xBDJZyGpI+gLIABT0
yci6YJRVP/MrHhAtgGR9pTi6DbC4WQVS6P1aghG56X16YA9yAgjJBimlM3NJP1BI
y1eQ5EAGE5N47GsvPu+fuOiyHrETvJ5MpvWviXsdHW33zHjYdy1uI/gzqv3baivK
vOm9n8ImPsJ4QOYVRjDdaccCAwEAAaNjMGEwHQYDVR0OBBYEFM0iSkzmYD4uXPAq
5u/kZMLRRryIMB8GA1UdIwQYMBaAFM0iSkzmYD4uXPAq5u/kZMLRRryIMA8GA1Ud
EwEB/wQFMAMBAf8wDgYDVR0PAQH/BAQDAgEGMA0GCSqGSIb3DQEBCwUAA4IBAQB9
PHxcp2cSaFj8QDQinDaEPdnKR5Ta5MaTe6/AN8KerDPOMY7BOOySrwx324TVTrrD
bOQkwKi7+ebIyCnQwJAehk1ZSvfCHizUgFWJ7hpb7aHBjv2CasthcGnd7/aJXJ7g
flEBVUsR2QhuZhbYVNuwdEtdWX6ttLRkax5A4Z7a/09A7KXeRBnPLsh2JQjGKe4M
Ud9l9dY4B1DCzwetUU+v3hODoSymT1KqElRh6xdS7HEcYi1AxjgaCqh97+7jC0IH
mxFn7RH872hbi+xs8cG8sKpoJF8xKK0laYKyalVs4lvp8vHWwcn7pHEtRqtVqJOj
VjZrOgfC3940PNGqogY2
-----END CERTIFICATE-----
"#;
    const SERVER_CERT_PEM: &str = r#"-----BEGIN CERTIFICATE-----
MIIDqTCCApGgAwIBAgIUWicm3nIU/aTbA7j7ROZztp2Kh3swDQYJKoZIhvcNAQEL
BQAwPTEbMBkGA1UEAwwSRmFrZSBSYWlscyBUZXN0IENBMR4wHAYDVQQKDBVQYXlt
ZW50IEdhdGV3YXkgVGVzdHMwHhcNMjYxMTMwMTMyODU4WhcNMzYxMTI3MTMyODU4
WjA6MRgwFgYDVQQDDA9mYWtlLXJhaWxzLnRlc3QxHjAcBgNVBAoMFVBheW1lbnQg
R2F0ZXdheSBUZXN0czCCASIwDQYJKoZIhvcNAQEBBQADggEPADCCAQoCggEBAOSR
NDFFhEZ9n4EQjGcGxjWmnbz8NRX/Ts8Pw1EBuX6ORSPGOSg7dxQxeEulxoXqUKMR
ogAXdnhERMZYiJ4vV9WHqLTqliFI+fujddtewhH4E67J3ywpDVAYvpMjCHvw62co
pQFVLogqSVbRx8icMWwgHL1n/oka5EM0KP0lhpruCEaLfjQqc5tl8SrvT6uWmmrz
LMW+PlGkcLNf6dggA0SsjJ1CD+UNh9QyNL9kZsJ41Ii1iI89CQ+XgzKTRIeUcFW1
ff7CkEXz8/1pvVCuhUcItSDCDmvZn5b6V9ELHgMPNYblcaZ7445CKNw2bspqHoBp
ATB9pU5mGxO4EkCbxdECAwEAAaOBozCBoDArBgNVHREEJDAigg9mYWtlLXJhaWxz
LnRlc3SCCWxvY2FsaG9zdIcEfwAAATAMBgNVHRMBAf8EAjAAMA4GA1UdDwEB/wQE
AwIFoDATBgNVHSUEDDAKBggrBgEFBQcDATAdBgNVHQ4EFgQUy9a2yY3rTmaMbKTY
wCIHrMiessIwHwYDVR0jBBgwFoAUzSJKTOZgPi5c8Crm7+RkwtFGvIgwDQYJKoZI
hvcNAQELBQADggEBABs6cuqbkHxKbbzpt73qrZVa61nSYrkTlVeBLFmAVvnfs2iv
bvMH2Ey7oqOlbt9FXRd5gXxDYna05c4m04JRGguDVJ+SGWDsNVbFSJyed0S9Yl7i
eafHiLT3F4obcQz4YA6Q0icVdc2Z2hRP2G6Gjz8RIRiuYoCInG7VDnRbMVAWDTmd
VbWay7Y07ZK6P4txBc+vNgmWUvvwf86jqo+pboh/v2HP9eRLQKAX4mk+/M6K6f1I
LHKOWp9u0W70ibgVXtkCS+9Weprqr+Rb5uyOHJnn1Tic1horJn0xoangbeDwrmi4
WHnmcdHSIkpAJdNcCX80AXiWY5/hsrgWO4eP4Is=
-----END CERTIFICATE-----
"#;
    const SERVER_KEY_PEM: &str = r#"-----BEGIN PRIVATE KEY-----
MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQDkkTQxRYRGfZ+B
EIxnBsY1pp28/DUV/07PD8NRAbl+jkUjxjkoO3cUMXhLpcaF6lCjEaIAF3Z4RETG
WIieL1fVh6i06pYhSPn7o3XbXsIR+BOuyd8sKQ1QGL6TIwh78OtnKKUBVS6IKklW
0cfInDFsIBy9Z/6JGuRDNCj9JYaa7ghGi340KnObZfEq70+rlppq8yzFvj5RpHCz
X+nYIANErIydQg/lDYfUMjS/ZGbCeNSItYiPPQkPl4Myk0SHlHBVtX3+wpBF8/P9
ab1QroVHCLUgwg5r2Z+W+lfRCx4DDzWG5XGme+OOQijcNm7Kah6AaQEwfaVOZhsT
uBJAm8XRAgMBAAECggEABFIQWVbAkNqNZNGswxfNhbRwFTiel5tbYIOiRAo9zjwf
PMq28uE+N4CrOaGDwVf0DUO8kGGL05XVclBjHhEJXoJxeHYEv31TKGQRysNISjGq
duqJpZqNuLQMX4NRL5KWyJJBSDyqzq0fSh0DY0c8ke2AzZMagc9N0vgN8aG/dnc8
mg/p6pYUSFSfnhiymqeNuo++6PREJ5TqkFz+oKDBsuEUGTGWlK/IR9Tk5s2jpFdj
42d6hS9luSco7d+1MxQTtIR9m7sN042WGQtrPCg7dRihY1Gf6wYGEoMrdSVduBcc
KMk/bAb060hVyvdDLiZsw8ZnaZ8N6KSb2dhl2nyLTwKBgQD596zgNW3LJ93ijuSB
YZOsfhhk9m93Go+RVcg8JOlNpd3pL+Z50bfc4a0VKWebNHQ14f71dnCtrwdiPgQQ
ZOW+ebV+vMzx079efDAgi5joSX+NBWQd2rdGz7zl02UUn1x9JhUnJ2GjHqR9IdpQ
3fZT7J0rpNTACfXTO33/huE+IwKBgQDqFVDCVJCZw30L8lIXeOwEDAdsBIRhXr4w
WPcd0IwFbTB0mZw+gQ653wZVEQCYT4A/+x8D7RwShimL4z3fjt+Tq2XQKl5F+r9i
b6gcOGZRvN8xjeF0lUd0UtkoxdssLxK5gHMemKX9buizwmhZAg89vb61M0Grbz7B
dx7kfsCZewKBgQDODiUsDd8cARkfkbs8DDu3jZp+X8cy32pJ2/Tb33GS2JA9kYbk
FMUEB+St9Ru7DVpesJWDssbf5dCoY4bmHMZmZd3/Q5OOJYczVBw4N9ssYKoMjc0h
7xH2BXkp20EP5u5PG/2D8SrDVJczr5xP3SkZtYs6Vv4p8Av8vKX45i73EQKBgG4T
K/DWF1FXLhxKDPRgtouIpIzU6vNmvAS8MShiAxYiLGEIQwLZaXVaPP4PiroU2Hg9
vG36N/M2B59ycowIAXbNaIklA0PhD9JYMzNiCitxp3sD/vr1n65Br0CPGeuDD0kP
8BJ5McUlPGQbjTodz9D2wxEuUzksjNQpEevc9vC1AoGADNJnE0LYpjaAQaNRCZ+w
e01pO4SanYLxrv07wUVgqlWGn2Mk/zKXPTj/7Se+YLw+fa3l9V6ruoFNYHPpyiTi
uBgryP1vEwZ4Tq/CYdYHMiedDB0mSDlkF0Oc/gmMM5X1zPXZ1ij+1L6P53LlnoBG
CNFVK0EXhLKeQtWTLLoFEQc=
-----END PRIVATE KEY-----
"#;
    const OTHER_KEY_PEM: &str = r#"-----BEGIN PRIVATE KEY-----
MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQDIpuNkS9PJaagx
5BsGp6UxwgmzjVTvkBHcxgPw1ibEJuiHFq8CexoojF27FxfAAWINRpbzZSXgegBL
6YNd66Ca9BIkurrHsWFe+/qAxiZJN+MycKR16nxAYlkpA3V9bbLJdGTMBZyIxSwJ
h6QTIYnP+7sxz63pYVONosPvNPHRGJRhO5IaXqT+armH0HhMMcnDNsXIrjs2S4bt
SUL1qD3jn++QcaJwP2s99lo+5e1C26QkaHOdQH+imvRW4rCa7GHTyDyVJ6suu47x
AqYqxDE5uPWeNGGPfJItqagiQq8bnelnuuU808lJV1/AA15rbH9tlyLm1XZBrPW3
4JTL5/qVAgMBAAECggEAN+UppihrbIm21YMeNjngTl6n1jFSTlP7bd1pfp8heHYA
Q5WBljbVwCLt/2686ntYJaua5F2ycfh6easosbKwcEn6fenYm0ViAxQ9ob7RLodX
jpcLcV+rUkIzZTX19kVnTzBR3fXYN895Z4Q2JDAtFFejO4qHf2Jh5KxJWasNi/oH
B1iCI8+4YosJGOizU1CJD8HwC7BU+40bG5sJUib1xef0yHOqp5hJtdMMwZVoSsbB
qcndJPfa43+3KeW7TbVY89qv/QFnYdJIDJOhwu9o0q7b126qrQ8ucgqdBuJxlR9g
530Zlt3JJQaSs3eJQcsJe3izgw/0BKnDXTkIDvRiZwKBgQDsAAmKbrD0z5Ph93fR
t06Gd3w6WIGaCMMRxVgTx1BDJhaZ2ZnYd24geYXXo3SbE80UXyzuEexM+jYW8hy8
wWsTd7iMy8m8x3+lq1refX2uLdIvhEZRkvi4XItMHcDTsdWlZW33B+BrIJaCDTuP
nTGXHh5Ztr9RWk2w89RVW0HrVwKBgQDZp/rhSzhm7umGYcYSPQZ7XDuqbQj33bH7
lflRfb+kIDkRZDBGnQji+NEIQoY5IVXU0O1DeRmLTzldc5/bnNz0Snfcfot92zYG
DE0dB8CqGPtYJ5EM4l9NJ69g0DRAJGgw15v3eBd35JgtRJbRQwvvgPmv40IcOrQO
AGNAvL/B8wKBgBRbSHdlZuQnB5WFOBOh4SceJVwPCFbWDKV6xUcneRfhsC9jIq8W
Vix87vuTwNojkhwAvapnZ1+YcZP3HF13vZm3SPb0GRmsh6ktp6/rWSzuDORGX55n
tAaLDQTqyBg6jbgvkJWvWz9CV1kudQXFRGLJmUqZxdTpmiv6TEV0krIPAoGAdCIE
4qDX/1QKlgElRiX5h2i3DUAQQPCxPqPO24RU9KWczYK/n226iCBqqBWWuHTo7xxq
/E1pK8OhwBMpgGw6GL6DJcr/cq+8K430t0CjtB6QPYEfC9jdMLW0BdwRhQfn7+ea
+HfDTd1StRSbxBwaCjivAQIpDBbma3IZgzkyt7ECgYEA5x/bqsLoME6s0oyg6Wn1
TSkmLdAVLJ44JVOrsePy0mYgyYsNVM9jVHWoV4szBK50RiAHZ6j6gnO4aP3gs7Oj
7/H2u4pZ9mvV1pyoSRZW9HZuUDkhczsedNh6K1GxTpNUp17JXXxJKLHBkYWYK4Eu
pf3mRR4XNeUgJzT10E3ur5k=
-----END PRIVATE KEY-----
"#;
    const CLIENT_CERT_PEM: &str = r#"-----BEGIN CERTIFICATE-----
MIIDdzCCAl+gAwIBAgIUWicm3nIU/aTbA7j7ROZztp2Kh3wwDQYJKoZIhvcNAQEL
BQAwPTEbMBkGA1UEAwwSRmFrZSBSYWlscyBUZXN0IENBMR4wHAYDVQQKDBVQYXlt
ZW50IEdhdGV3YXkgVGVzdHMwHhcNMjYxMTMwMTMyODU4WhcNMzYxMTI3MTMyODU4
WjA3MRUwEwYDVQQDDAx3aGVlbC1jbGllbnQxHjAcBgNVBAoMFVBheW1lbnQgR2F0
ZXdheSBUZXN0czCCASIwDQYJKoZIhvcNAQEBBQADggEPADCCAQoCggEBAJVL/mfj
2fR7pPymSKLisO7bbB2X9vS4p482LyXHJbqLDVrpM/CLedjFgrNz6D1nftGKJ+Eg
3XQoEdt32ZKFaq/DxPsz1ZaY6KbVDD0CqyjkpX00VHLhRVPrlj1HysWeoYs8urCk
5AAX1y0ZS6SPF+wsDtzoaF6qSNjeDa2ObTrJsH13m4qmeVLE252CGitTsEybQQQA
5LQaZ867IrY+QRZO9hczzMRo7XOKuui9Mng1z/PaSAqoGhYfzb2GaWyzJ6cIp94e
+N9r7/VCB9AzIY0GxAERvX1kIPzUMreA47xqxBDfkehtk3M1MCUFEwYuUlZsbuJS
b7a6TF/pEzJT3AUCAwEAAaN1MHMwDAYDVR0TAQH/BAIwADAOBgNVHQ8BAf8EBAMC
BaAwEwYDVR0lBAwwCgYIKwYBBQUHAwIwHQYDVR0OBBYEFEqbq2zBOn2fz9X7D98z
aCzgQ2EDMB8GA1UdIwQYMBaAFM0iSkzmYD4uXPAq5u/kZMLRRryIMA0GCSqGSIb3
DQEBCwUAA4IBAQAzDeAZN4CFlTqoIw7SYWCZ7vCEr46MAPVIdUweDiddifmOvpQ3
RYvJ35Z9lGZizFYyu81reFFD9Hr+Sxpus3d+4OQWorPk1hN/Tk12fMksdTJUB2P7
J1NFmBMH5WvtROClj8Won0DzxSR51TLwro722BehIrmidLeTV+3dBcgVJKePejRW
gRQSRbM/MCQLhPCQFLYMB1MOKGDzp70tONFS7jGl3DMY7k9IGyXw/El8Kq50J6KZ
ghZoxGhdMwEPIfPLgpYKdfFCiU5PsDDtnbmYfpscNDPj8ACxPdPlKpa+RwIQ/yEy
ovF0AGMNAgrNQLrAGR2nHNGiq/vfv7LxlD31
-----END CERTIFICATE-----
"#;

    #[test]
    fn builds_a_server_only_tls_config() {
        let config =
            server_config_from_pem(SERVER_CERT_PEM.as_bytes(), SERVER_KEY_PEM.as_bytes(), None)
                .expect("server config");
        assert_eq!(config.alpn_protocols, vec![b"http/1.1".to_vec()]);
    }

    #[test]
    fn builds_an_mtls_config_from_the_internal_ca() {
        let config = server_config_from_pem(
            SERVER_CERT_PEM.as_bytes(),
            SERVER_KEY_PEM.as_bytes(),
            Some(CA_PEM.as_bytes()),
        )
        .expect("mtls config");
        assert_eq!(config.alpn_protocols, vec![b"http/1.1".to_vec()]);
        // A client certificate is not server material; the helper must still parse it (the CA
        // verifier is what accepts it at handshake time).
        assert!(parse_certificates(CLIENT_CERT_PEM.as_bytes()).is_ok());
    }

    #[test]
    fn rejects_missing_or_malformed_material() {
        let error = server_config_from_pem(b"", SERVER_KEY_PEM.as_bytes(), None)
            .expect_err("missing certificate");
        assert!(error.contains("no certificates"), "{error}");
        let error =
            server_config_from_pem(SERVER_CERT_PEM.as_bytes(), b"", None).expect_err("missing key");
        assert!(error.contains("no key"), "{error}");
        let error = server_config_from_pem(b"not a pem", SERVER_KEY_PEM.as_bytes(), None)
            .expect_err("malformed certificate");
        assert!(error.contains("certificate"), "{error}");
        // A certificate that does not match the key is rejected by rustls.
        let other_key = OTHER_KEY_PEM;
        let error = server_config_from_pem(SERVER_CERT_PEM.as_bytes(), other_key.as_bytes(), None)
            .expect_err("mismatched key");
        assert!(error.contains("certificate/key"), "{error}");
    }

    #[test]
    fn the_config_paths_are_optional_and_paired() {
        let mut config = Config::test_config(":memory:");
        assert!(server_config(&config).expect("plain").is_none());
        config.tls_cert_path = Some("/nonexistent/server.crt".to_owned());
        let error = server_config(&config).expect_err("pair");
        assert!(error.contains("set together"), "{error}");
        config.tls_key_path = Some("/nonexistent/server.key".to_owned());
        let error = server_config(&config).expect_err("read cert");
        assert!(error.contains("FAKE_RAILS_TLS_CERT_PATH"), "{error}");
        config.tls_ca_path = Some("/nonexistent/ca.crt".to_owned());
        let error = server_config(&config).expect_err("read cert first");
        assert!(error.contains("FAKE_RAILS_TLS_CERT_PATH"), "{error}");
    }
}
