[English](README.md) | **Türkçe**

# apisunset

[![CI](https://github.com/yilmazmurad/apisunset/actions/workflows/ci.yml/badge.svg)](https://github.com/yilmazmurad/apisunset/actions/workflows/ci.yml)
![MSRV](https://img.shields.io/badge/MSRV-1.85-blue)
![Lisans](https://img.shields.io/badge/lisans-MIT%20OR%20Apache--2.0-green)

Rust'ta API kullanımdan kaldırma (deprecation) duyurusunu standart yoldan yapın:
**`Deprecation` (RFC 9745)**, **`Sunset` (RFC 8594)** başlıkları ve ilgili `Link` ilişkileri;
az bağımlılıklı bir builder, istemci tarafı ayrıştırıcı ve Axum, Hyper veya Tonic'e doğrudan
takılabilen bir **Tower katmanı**.

RFC 9745 Mart 2025'te yayımlandı ve `Deprecation` başlığını Structured Field Date
(`@1688169599`) olarak standartlaştırdı; `Sunset` ise HTTP-date kullanmaya devam ediyor.
Rust ekosisteminde şimdiye kadar yalnızca Rocket'a özel bir makro vardı; `apisunset`
framework'ten bağımsızdır.

## Özellikler

- `Policy` builder → `Deprecation`, `Sunset` ve `Link: <…>; rel="deprecation"|"sunset"` başlıkları
- `Policy::validate()` spesifikasyon hatalarını yakalar (sunset tarihi deprecation'dan önce, kodlanamayan link)
- **İstemciler/SDK'lar** için `Notice::from_headers()`: yanıtlardaki deprecation bilgisini algılar, sunset'e kalan süreyi hesaplar
- `SunsetLayer` (Tower ara katmanı):
  - yol kuralları: `exact`, segment duyarlı `prefix` (`/v1`, `/v1/x` ile eşleşir ama `/v10` ile eşleşmez), `any`, isteğe bağlı HTTP metodu filtresi
  - ilk eşleşen kural kazanır; handler'ın zaten koyduğu başlıklar asla ezilmez
  - isteğe bağlı `enforce_sunset(true)`: sunset tarihi geçince handler'ı çağırmadan `410 Gone` döner
  - deterministik testler için değiştirilebilir saat (clock)
- Kendi tarih kodu: IMF-fixdate, RFC 850 ve asctime ayrıştırma, sf-date — **chrono/time bağımlılığı yok**
- Çalışma zamanı bağımlılıkları: `http` (varsayılan `tower` özelliğiyle `tower-service`, `tower-layer`, `pin-project-lite`); `#![forbid(unsafe_code)]`

## Kurulum

crates.io'da yayımlanmadı — git bağımlılığı olarak ekleyin:

```sh
cargo add --git https://github.com/yilmazmurad/apisunset
# Tower katmanı olmadan:
cargo add --git https://github.com/yilmazmurad/apisunset --no-default-features
```

## Kullanım

### Sunucu: Tower / Axum

```rust,ignore
use apisunset::{Policy, Rule, SunsetLayer, unix};
use http::Method;

let v1 = Policy::new()
    .deprecated_at(unix(1_767_225_600)) // 2026-01-01T00:00:00Z
    .sunset_at(unix(1_798_761_600))     // 2027-01-01T00:00:00Z
    .deprecation_link("https://api.example.com/docs/migrate-to-v2");
v1.validate().expect("geçerli politika");

let layer = SunsetLayer::new()
    .rule(Rule::prefix("/v1", v1))
    .rule(
        Rule::exact("/reports/legacy", Policy::new().sunset_at(unix(1_735_689_600)))
            .method(Method::GET),
    )
    .enforce_sunset(true); // sunset tarihi geçince 410 Gone

// axum:  Router::new().route(...).layer(layer)
// tower: ServiceBuilder::new().layer(layer).service(svc)
```

`/v1` altındaki yanıtlar şu başlıkları taşır:

```text
deprecation: @1767225600
sunset: Fri, 01 Jan 2027 00:00:00 GMT
link: <https://api.example.com/docs/migrate-to-v2>; rel="deprecation"; type="text/html"
```

### Ara katman olmadan

```rust,ignore
use apisunset::{Policy, unix};

let mut headers = http::HeaderMap::new();
Policy::new().sunset_at(unix(1_798_761_600)).apply(&mut headers);
assert_eq!(headers["sunset"], "Fri, 01 Jan 2027 00:00:00 GMT");
```

### İstemci: deprecation algılama

```rust,ignore
use apisunset::{Notice, unix};

let mut headers = http::HeaderMap::new();
headers.insert("deprecation", "@1767225600".parse().unwrap());
headers.insert("sunset", "Fri, 01 Jan 2027 00:00:00 GMT".parse().unwrap());

let notice = Notice::from_headers(&headers);
let now = unix(1_796_083_200); // 2026-12-01
if notice.is_deprecated(now) {
    let days = notice.time_until_sunset(now).unwrap().as_secs() / 86_400;
    // log::warn!("uç nokta kullanımdan kaldırıldı, sunset'e {days} gün var");
}
```

Çalıştırılabilir demo: `cargo run --example demo`.

## Testler

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo test --no-default-features
cargo +1.85 test   # MSRV
```

CI (GitHub Actions); fmt, clippy, stable üzerinde testler (Linux/macOS/Windows), özellik
matrisi ve MSRV derlemesini çalıştırır.

## Kaynaklar

- [RFC 9745 – Deprecation HTTP yanıt başlığı](https://www.rfc-editor.org/rfc/rfc9745)
- [RFC 8594 – Sunset HTTP başlığı](https://www.rfc-editor.org/rfc/rfc8594)
- [RFC 9651 – Structured Field Values (Date)](https://www.rfc-editor.org/rfc/rfc9651#section-3.3.7)
- [RFC 9110 §5.6.7 – HTTP-date](https://www.rfc-editor.org/rfc/rfc9110#section-5.6.7)

## Lisans

[MIT](LICENSE-MIT) veya [Apache-2.0](LICENSE-APACHE) lisanslarından birini seçerek kullanabilirsiniz.
