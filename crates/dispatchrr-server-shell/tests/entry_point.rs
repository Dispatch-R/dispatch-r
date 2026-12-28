//! Decision records 0004 and 0011 give four reasons to refuse a plain-http
//! request. These tests cover each reason.

use std::error::Error;

use dispatchrr_server_shell::entry_point::{PlainHttp, Refusal};
use http::{Method, Request};
use ipnet::IpNet;

const PHONE: &str = "fd00::30";
const VPN: &str = "100.64.0.0/10";
const HOME: &str = "2001:db8:5::/48";

type TestResult = Result<(), Box<dyn Error>>;
type Answer = Result<(), Refusal>;

fn check(source: &str, uri: &str, headers: &[(&str, &str)]) -> Result<Answer, Box<dyn Error>> {
    check_method(Method::GET, source, uri, headers)
}

fn check_method(
    method: Method,
    source: &str,
    uri: &str,
    headers: &[(&str, &str)],
) -> Result<Answer, Box<dyn Error>> {
    let entry_point = PlainHttp {
        own_addresses: ["trains.example", "fd00::5", "[fd00::6]"]
            .map(str::to_owned)
            .to_vec(),
        local_networks: vec![VPN.parse()?, HOME.parse()?],
    };
    let mut request = Request::builder().method(method).uri(uri);

    for (name, value) in headers {
        request = request.header(*name, *value);
    }

    let (parts, ()) = request.body(())?.into_parts();
    Ok(entry_point.check(source.parse()?, &parts))
}

fn check_from(source: &str) -> Result<Answer, Box<dyn Error>> {
    check(source, "/", &[("host", "trains.example:8080")])
}

fn check_host(host: &str) -> Result<Answer, Box<dyn Error>> {
    check(PHONE, "/", &[("host", host)])
}

fn check_with(name: &str, value: &str) -> Result<Answer, Box<dyn Error>> {
    let host = ("host", "trains.example:8080");
    check(PHONE, "/", &[host, (name, value)])
}

// RFC 1918, RFC 3927, RFC 1122, RFC 4193, and RFC 4291 set these networks aside
// for local use.
#[test]
fn local_addresses_are_accepted() -> TestResult {
    for network in [
        "10.0.0.0/8",
        "172.16.0.0/12",
        "169.254.0.0/16",
        "127.0.0.0/8",
        "::1/128",
        "fc00::/7",
        "fe80::/10",
    ] {
        assert_ends_are_local(network)?;
    }

    assert_eq!(check_from("::ffff:127.0.0.1")?, Ok(()));

    Ok(())
}

#[test]
fn networks_in_the_settings_count_as_local() -> TestResult {
    assert_ends_are_local(VPN)?;
    assert_ends_are_local(HOME)
}

fn assert_ends_are_local(network: &str) -> TestResult {
    let network: IpNet = network.parse()?;

    for end in [network.network(), network.broadcast()] {
        assert_eq!(check_from(&end.to_string())?, Ok(()), "{end}");
    }

    Ok(())
}

#[test]
fn internet_addresses_are_refused() -> TestResult {
    for source in ["203.0.113.9", "2001:db8::7", "::ffff:203.0.113.9"] {
        let address = source.parse()?;
        assert_eq!(check_from(source)?, Err(Refusal::NotLocal(address)));
    }

    Ok(())
}

#[test]
fn requests_from_a_proxy_are_refused() -> TestResult {
    for name in [
        "forwarded",
        "via",
        "x-forwarded-for",
        "x-forwarded-proto",
        "x-real-ip",
        "x-client-ip",
        "true-client-ip",
        "cf-connecting-ip",
    ] {
        let refusal = Refusal::FromProxy(name.parse()?);
        assert_eq!(check_with(name, "203.0.113.9")?, Err(refusal));
    }

    Ok(())
}

#[test]
fn the_addresses_of_this_server_are_accepted() -> TestResult {
    for host in [
        "trains.example",
        "Trains.Example:8080",
        "[fd00::5]:8080",
        "[fd00:0:0::5]",
        "[fd00::6]",
    ] {
        assert_eq!(check_host(host)?, Ok(()), "{host}");
    }

    Ok(())
}

#[test]
fn other_addresses_are_refused() -> TestResult {
    for host in [
        "attacker.example",
        "trains.example.attacker.example",
        "198.51.100.20",
        "[fd00::7]",
        "",
        "not a host",
    ] {
        assert_eq!(check_host(host)?, Err(Refusal::NotOurAddress), "{host}");
    }

    Ok(())
}

#[test]
fn a_request_must_name_one_host() -> TestResult {
    let ours = ("host", "trains.example");
    let other = ("host", "attacker.example");
    let refused = Err(Refusal::NotOurAddress);

    assert_eq!(check(PHONE, "/", &[])?, refused);
    assert_eq!(check(PHONE, "/", &[ours, other])?, refused);
    assert_eq!(check(PHONE, "http://attacker.example/", &[ours])?, refused);
    assert_eq!(check(PHONE, "http://trains.example/", &[ours])?, Ok(()));

    Ok(())
}

#[test]
fn requests_from_the_pages_of_this_server_are_accepted() -> TestResult {
    assert_eq!(check_with("origin", "http://trains.example:8080")?, Ok(()));
    assert_eq!(check_with("sec-fetch-site", "same-origin")?, Ok(()));
    assert_eq!(check_with("sec-fetch-site", "none")?, Ok(()));

    Ok(())
}

#[test]
fn requests_from_the_pages_of_other_websites_are_refused() -> TestResult {
    for (name, value) in [
        ("origin", "http://attacker.example"),
        ("origin", "http://trains.example:8123"),
        ("origin", "https://trains.example:8080"),
        ("origin", "null"),
        ("sec-fetch-site", "cross-site"),
        ("sec-fetch-site", "same-site"),
    ] {
        let result = check_with(name, value)?;
        assert_eq!(result, Err(Refusal::FromAnotherSite), "{name}: {value}");
    }

    Ok(())
}

#[test]
fn a_link_on_another_website_can_open_a_page() -> TestResult {
    let host = ("host", "trains.example");
    let site = ("sec-fetch-site", "cross-site");
    let link = [host, site, ("sec-fetch-dest", "document")];
    let origin = ("origin", "http://attacker.example");
    let form = [host, site, ("sec-fetch-dest", "document"), origin];
    let frame = [host, site, ("sec-fetch-dest", "iframe")];

    assert_eq!(check(PHONE, "/", &link)?, Ok(()));
    assert_eq!(check(PHONE, "/", &form)?, Err(Refusal::FromAnotherSite));
    assert_eq!(check(PHONE, "/", &frame)?, Err(Refusal::FromAnotherSite));

    Ok(())
}

const HOST: (&str, &str) = ("host", "trains.example:8080");
const OWN_ORIGIN: (&str, &str) = ("origin", "http://trains.example:8080");

#[test]
fn a_change_needs_an_origin() -> TestResult {
    let same_site = ("sec-fetch-site", "same-origin");
    let other_origin = ("origin", "http://attacker.example");

    for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
        let answer = |headers: &[_]| check_method(method.clone(), PHONE, "/", headers);

        assert_eq!(answer(&[HOST, OWN_ORIGIN])?, Ok(()), "{method}");
        assert_eq!(answer(&[HOST])?, Err(Refusal::NoOrigin), "{method}");
        assert_eq!(
            answer(&[HOST, same_site])?,
            Err(Refusal::NoOrigin),
            "{method}"
        );
        assert_eq!(
            answer(&[HOST, other_origin])?,
            Err(Refusal::FromAnotherSite),
            "{method}"
        );
    }

    Ok(())
}

#[test]
fn reading_a_page_needs_no_origin() -> TestResult {
    for method in [Method::GET, Method::HEAD] {
        let answer = check_method(method.clone(), PHONE, "/", &[HOST])?;
        assert_eq!(answer, Ok(()), "{method}");
    }

    // Some programs ask to switch to HTTP/2 with every request. See RFC 7540,
    // section 3.2.
    assert_eq!(check_with("upgrade", "h2c")?, Ok(()));

    Ok(())
}

// The server has to accept `websocket` in the `Upgrade` header in capital or
// small letters. See RFC 6455, section 4.2.1. The header can list several
// protocols. See RFC 9110, section 7.8.
#[test]
fn a_web_socket_needs_an_origin() -> TestResult {
    for name in ["websocket", "WebSocket", "h2c, websocket"] {
        let upgrade = ("upgrade", name);
        let other_origin = ("origin", "http://attacker.example");

        for (headers, expected) in [
            (vec![HOST, upgrade], Err(Refusal::NoOrigin)),
            (vec![HOST, upgrade, OWN_ORIGIN], Ok(())),
            (
                vec![HOST, upgrade, other_origin],
                Err(Refusal::FromAnotherSite),
            ),
        ] {
            assert_eq!(check(PHONE, "/", &headers)?, expected, "{headers:?}");
        }
    }

    let two_lines = [HOST, ("upgrade", "h2c"), ("upgrade", "websocket")];
    assert_eq!(check(PHONE, "/", &two_lines)?, Err(Refusal::NoOrigin));

    // Over HTTP/2, a browser opens a WebSocket with CONNECT. See RFC 8441.
    let answer = check_method(Method::CONNECT, PHONE, "/", &[HOST])?;
    assert_eq!(answer, Err(Refusal::NoOrigin));

    Ok(())
}

#[test]
fn a_refusal_names_the_address_or_the_header() -> TestResult {
    let address = Refusal::NotLocal("203.0.113.9".parse()?).to_string();
    let header = Refusal::FromProxy("via".parse()?).to_string();
    assert!(address.contains("203.0.113.9") && header.contains("via"));

    Ok(())
}
