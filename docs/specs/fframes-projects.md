# Dự án fframes · Timeline kéo thả và cảnh viết bằng Rust

**Đề xuất kiến trúc và kế hoạch triển khai · 27/12/2026 · Emotion Studio cho macOS**

**Mỗi dự án của app là một dự án fframes thật.** Timeline vẫn là dữ liệu để kéo thả ngay lập tức. Cảnh viết bằng Rust dùng được shader, vòng lặp, thư viện và mọi thứ khác của fframes. Người dùng không phải cài Rust.

**Trạng thái** — Đã có trong app. Mỗi dự án tạo ra là một crate fframes, cảnh Rust chạy được từ xem trước tới xuất file, kiểm thử tự động chạy trên Linux. **Chưa chạy trên macOS:** sandbox, liên kết không cần Xcode và tốc độ Metal vẫn là các câu hỏi ở [mục 6](#6-bốn-câu-hỏi-phải-trả-lời-trên-mac). Developer ID và notarize được dời lại, nên MAC-4 chưa cần trả lời.

**Không cần tương thích ngược.** App chưa có người dùng, nên định dạng dự án được đổi tự do và không viết mã chuyển đổi.

## 1. Vấn đề

fframes nhận một `struct` Rust cài đặt trait `Video` và biên dịch thành chương trình dựng video. App hiện có đúng một chương trình như vậy, [viết sẵn trong app](../../crates/render/src/composition.rs), và đọc `project.json` để biết phải vẽ gì. Vì vậy dự án chỉ có bảy loại nội dung mà [`Content`](../../crates/project/src/lib.rs) liệt kê: `Rect`, `Glow`, `Text`, `FrameCounter`, `Image`, `Video` và `Audio`. Shader, đồ thị tính từ dữ liệu, 3D hay một hiệu ứng riêng đều phải chờ app ra bản mới.

| Mục tiêu | Không thuộc phạm vi |
| --- | --- |
| Dùng được API của fframes trong một clip | Sửa trực quan mọi dòng code Rust |
| Kéo, cắt, sửa chữ không phải chờ biên dịch | Tự cài thư viện Rust bất kỳ trong app |
| Agent viết và sửa được cảnh | Chạy cảnh Rust trên Windows và Linux ở bản đầu |
| Cảnh hỏng không làm mất việc hay làm sập app | Đọc dự án tạo bằng các bản trước |

## 2. Giải pháp

**Vị trí và thời gian là dữ liệu. Hình ảnh của một cảnh là code.** Timeline có thêm loại clip `Scene`, trỏ tới một tệp trong `src/scenes`:

```json
{
  "start": 60,
  "duration": 120,
  "content": {
    "Scene": {
      "scene": "bars", "x": 0, "y": 0, "width": 1920, "height": 1080,
      "props": { "color": "#fde68a", "count": 24 }
    }
  }
}
```

```text
du-an/
├── project.json          timeline, app ghi
├── Cargo.toml            app ghi: một crate Rust thật
├── src/
│   ├── main.rs           app ghi: khởi động engine
│   └── scenes/
│       ├── mod.rs        app ghi: danh sách cảnh
│       └── bars.rs       người dùng hoặc agent viết
├── assets/
└── .cache/scenes/        chương trình đã biên dịch, xóa được
```

```text
Emotion Studio ──(khung 75 của cảnh)──▶ chương trình của dự án (sandbox)
      ▲                                   ├─ cảnh của người dùng
      └──────(một lớp ảnh trong suốt)─────└─ engine dựng sẵn: fframes, Skia, FFmpeg
```

App vẽ mọi clip khác, đặt lớp ảnh của cảnh vào đúng chỗ rồi tự mã hóa. Vì vậy một cảnh hỏng chỉ mất lớp của nó, và chương trình của dự án không cần quyền ghi tệp.

| Thành phần | Vai trò |
| --- | --- |
| **Engine** ([`emotion-engine`](../../crates/engine/src/lib.rs)) | Thư viện động chứa fframes, Skia, FFmpeg và `emotion-render`. `cargo xtask engine` tạo cả gói gồm engine và `rustc`. |
| **Biên dịch** ([`emotion-scenes`](../../crates/scenes/src/lib.rs)) | Gọi thẳng `rustc` đi kèm, không qua Cargo, nên không tải gói và không chạy `build.rs`. Giữ sáu chương trình gần nhất để hoàn tác không phải biên dịch lại. |
| **Tiến trình của dự án** | Nhận số khung và trả điểm ảnh. Quá 10 giây cho một khung thì bị dừng. |
| **Bản vẽ chung** ([`Composition`](../../crates/render/src/composition.rs)) | App và `cargo run` dùng cùng mã vẽ timeline. |

**Chạy ngoài app.** `cargo run --release -- render film.mp4` và `cargo run --release -- still 60 khung.png` vẽ đúng dự án đó. Bản phát hành trỏ tới engine theo tag `v…` của repo này, bản phát triển trỏ tới thư mục mã nguồn. Người biết Rust có thể sửa `Cargo.toml` để thêm crate: xóa dòng đầu của tệp thì app không ghi đè nữa. App không dùng các crate thêm đó.

**Engine tới máy người dùng thế nào.** Bản cài không kèm engine. Cảnh fframes là chức năng chính, nên ngay lần mở đầu tiên app tự tải gói của đúng phiên bản đó từ GitHub Releases và cài vào thư mục `models`. Thanh tiêu đề hiện "Setting up 34%", bấm vào để xem hoặc hủy trong **Settings → Local models**. Khi lỗi, app thử lại sau 15 giây, 1, 5, 15 và 30 phút, và ở lần mở sau. Nút **Finish setup** thử lại ngay. Gói Linux nặng 243 MB, mở ra khoảng 1 GB. Mỗi bản app được build kèm SHA-256 của gói ([`engine.sh`](../../.github/release/engine.sh)), nên tệp khác bị từ chối. Trong lúc chờ, phần còn lại của app dùng bình thường và cảnh hiện "Getting ready…". Lên phiên bản mới, app cài engine mới ở lần mở đầu và xóa engine cũ.

**Props.** Clip đưa số, chữ và cờ cho cảnh. Kéo thanh chỉnh hay đổi màu không biên dịch lại và là một bước hoàn tác. Dòng `//! speed: 0..4` ở đầu tệp cho số `speed` một thanh chỉnh, prop `color` có bảng màu.

**Ai viết cảnh.** Có ba cách: chọn mẫu trong Catalog, nhờ agent, hoặc sửa tệp bằng một trình soạn thảo khác. App nhận tệp sửa bên ngoài trong khoảng 2 giây và ghi thành một bước hoàn tác. Bản bị thay được giữ trong `.cache/old-scenes`.

**Khung vẽ của cảnh** có đúng tỉ lệ của khung chứa clip và lớn nhất có thể trong video: 1920 × 1080 khi phủ toàn video 16:9, 1080 × 1080 trong mọi khung vuông. Kéo khung sang tỉ lệ khác thì cảnh được dàn lại, hình tròn vẫn tròn. Kiểm thử: `a_scene_keeps_its_shape_in_every_box`.

### Các hướng đã loại

| Hướng | Lý do |
| --- | --- |
| Thêm dần loại nội dung vào `Content` | Mỗi hiệu ứng mới vẫn phải chờ bản app mới, không bao giờ bằng fframes. |
| Code là nguồn duy nhất, app sửa ngược vào code | Giá trị nằm trong hằng số, vòng lặp hay phép tính không sửa trực quan được. Remotion ghi rõ giới hạn này trong tài liệu của họ. Kéo thả cũng phải chờ biên dịch. |
| Nạp cảnh thẳng vào app | Một lỗi trong cảnh làm sập app. Vá nóng tại chỗ còn hỏng khi `struct` đổi cấu trúc. |
| WebAssembly | fframes tắt bộ dựng, bộ mã hóa và GPU khi build cho `wasm32`. |
| Chạy Cargo trên máy người dùng | Lần build đầu mất khoảng 95 giây trên máy thử, tốn vài GB và cần cài thêm công cụ. |

## 3. Số đo

Đo trên Linux, 4 nhân, **vẽ bằng CPU**, tháng 12/2026, với fframes `1.5.1-rc.2` và Rust `1.99.1`. Số trên Mac sẽ khác.

| Việc | Kết quả |
| --- | --- |
| Biên dịch lại sau khi sửa cảnh | Trung vị 111 ms, chậm nhất 114 ms trong 5 lần |
| Khởi động lại tiến trình của dự án | 3 ms |
| Gửi lệnh và nhận một khung 1080p | Thêm 0,74 ms (trung vị), đo ở bản nháp trước bộ thử |
| Vẽ 1080p có shader toàn màn hình, 180 thanh và chữ | p95 51–54 ms qua ba lần chạy. Khung đầu tiên, chưa có shader: 11 ms. **CPU chưa đủ 30 fps.** |
| Xuất 6 giây 1080p, 180 khung | 6,2 giây, MPEG-4 |
| Engine và metadata trên đĩa | 456 MB sau khi giải nén. Bản đo trước nén `xz` còn khoảng 92 MB. |
| `rustc` cho Mac arm64, đã nén | 51 MB, thêm 31 MB thư viện chuẩn |

Cùng một mã nguồn, chương trình build bằng Cargo và bằng `rustc` trong gói vẽ ra ba khung giống nhau từng điểm ảnh.

Mã dành cho Mac đã qua kiểm tra kiểu cho `aarch64-apple-darwin`. Cách liên kết không cần Xcode đã tạo được chương trình arm64 có chữ ký ad-hoc từ Linux, nhưng **chưa chạy lần nào trên macOS**.

## 4. An toàn và quyền

**Rủi ro L4.** Thay đổi này chạy mã máy từ thư mục dự án và đổi dữ liệu lâu dài. Xem [mức rủi ro](../verification.md).

- **Cảnh Rust có toàn quyền của một chương trình.** Trên macOS, tiến trình của dự án luôn chạy trong sandbox từ chối mặc định: chỉ đọc dự án, engine và thư viện hệ thống, không có mạng, không chạy lệnh. Áp dụng cả với dự án do app tạo. **Linux và Windows chưa có sandbox**, nên engine chỉ dùng để phát triển ở đó và không được đóng gói. Thiếu engine thì Catalog ẩn mẫu cảnh.
- **Biên dịch cũng nằm trong sandbox.** `include_bytes!` có thể đọc tệp bất kỳ ngay lúc biên dịch và đưa vào hình. `rustc` chỉ được đọc mã cảnh và gói engine.
- **Chép dự án thì biên dịch lại.** App không dùng chương trình có sẵn trong thư mục nhận từ người khác.
- **App xuất file như trước**, nên EXP-01 giữ nguyên. Cảnh lỗi làm export dừng và báo khung bị lỗi.
- **Tin cậy dự án giữ nguyên ý nghĩa.** Nó chỉ quyết định việc duyệt tin nhắn gửi đi (CHAT-01), không cho phép chạy code ngoài sandbox.
- **Agent được sửa `src/scenes/`**, ngoài `project.json`. App ghi `main.rs` và `Cargo.toml`. Các bước hỏi quyền của CLI giữ nguyên.
- **Không bật bộ mã hóa GPL.** Mẫu dự án gốc của fframes bật `h264` và `libav-agree-gpl`. Mẫu của app bỏ cả hai.
- **Engine và `rustc` phải khớp tuyệt đối.** Cả hai được ghim theo bản app và kiểm tra SHA-256. Sau khi app cập nhật, mỗi dự án được biên dịch lại ở lần mở đầu tiên.

## 5. Hành vi cần đạt

| Cho trước | Khi | Kết quả quan sát được | Bằng chứng |
| --- | --- | --- | --- |
| **Bình thường:** dự án mới | Mở thư mục và chạy `cargo run` | Dự án là một crate hợp lệ, vẽ cùng khung hình với app | Kiểm thử thư viện trên thư mục tạm |
| **Bình thường:** clip cảnh có `props.color` | Đổi màu trên thanh công cụ của khung xem trước | Hình đổi ngay, không biên dịch, hoàn tác một bước | Kiểm thử `History`, kịch bản Rune |
| **Bình thường:** cảnh nằm dưới clip chữ | Xem trước rồi xuất | Khung xem trước khớp MP4 đã giải mã (VIDEO-01) | Dự án mẫu trong [GOLDEN.md](../../crates/render/GOLDEN.md) |
| **Bình thường:** agent sửa `bars.rs` và timeline trong một lượt | Nhấn ⌘Z một lần | Cả code và timeline trở về trước lượt đó | Kiểm thử `History` với tệp cảnh |
| **Ranh giới:** clip cảnh bắt đầu ở khung 60 | Vẽ khung 60 | Cảnh nhận khung 0 của riêng nó | Kiểm thử `emotion-render` |
| **Ranh giới:** track bị khóa | Agent đổi `props` của clip trên track đó | Bị từ chối, tài liệu không đổi (TL-01) | Kiểm thử `emotion-project` |
| **Ranh giới:** dự án không có cảnh Rust | Mở và xuất | Không chạy bộ biên dịch | Kiểm thử với gói engine bị thiếu |
| **Lỗi:** code sai cú pháp hoặc sai kiểu | Lưu tệp | Giữ hình của bản chạy được gần nhất. Báo tệp, dòng và nội dung lỗi, agent nhận cùng thông tin | Kiểm thử lỗi biên dịch, kịch bản Rune |
| **Lỗi:** cảnh panic hoặc lặp vô hạn | Vẽ khung đó | App vẫn phản hồi, tiến trình bị dừng, clip hiện trạng thái lỗi. Export dừng và giữ tệp cũ ở đích | Kiểm thử tiến trình, kiểm thử export |
| **Lỗi:** cảnh đọc tệp ngoài dự án hoặc mở mạng | Biên dịch hoặc vẽ | Bị từ chối, không có dữ liệu ra ngoài | Phép thử MAC-2 và một ca `include_bytes!` |
| **Lỗi:** clip trỏ tới cảnh không tồn tại | Mở dự án | Phần còn lại vẫn vẽ, clip báo thiếu cảnh, export bị chặn | Kiểm thử `emotion-render` |

Quy tắc và phép thử tương ứng: PRJ-02 và SCENE-01 tới SCENE-04 trong [quy tắc sản phẩm](../product/rules.md).

**Khôi phục.** Bước hoàn tác giữ nội dung tệp cảnh cùng thay đổi timeline. Chương trình đã biên dịch nằm trong cache và xóa được bất kỳ lúc nào.

## 6. Bốn câu hỏi phải trả lời trên Mac

| Mã | Câu hỏi | Đạt khi | Nếu không đạt |
| --- | --- | --- | --- |
| MAC-1 | Biên dịch được khi không có Xcode? | Chương trình liên kết bằng `rust-lld` và chạy được | App yêu cầu cài Xcode Command Line Tools khi tạo cảnh đầu tiên. |
| MAC-2 | Metal và VideoToolbox chạy trong sandbox? | Hình giống lúc không sandbox, bốn phép thoát ra ngoài đều bị chặn | Nới hồ sơ theo nhật ký. Nếu vẫn không được, để cảnh vẽ trong sandbox và app mã hóa. Phương án cuối là hỏi riêng trước khi chạy dự án không do máy này tạo. |
| MAC-3, MAC-4 | App đã ký được chạy file vừa biên dịch? | `.app` tự biên dịch và chạy dự án, cả khi có quarantine | Thử lại quyền của hardened runtime. App hiện chưa có chữ ký nhà phát hành, nên MAC-3 đủ để làm tiếp. MAC-4 phải đạt trước bản phát hành có notarize. |
| MAC-5 | Metal đủ nhanh ở 1080p? | p95 không quá 33,3 ms | Xem trước ở độ phân giải thấp hơn, xuất vẫn đủ nét. Bộ dựng hiện có đã nhận tỷ lệ này. Trên CPU, 540p mất 13 ms (p95). |

Trong bốn câu, chỉ MAC-1 đến MAC-3 có thể đổi kiến trúc. Bộ thử cũng đo tốc độ biên dịch, lỗi có số dòng và việc cô lập cảnh hỏng.

## 7. Các mốc

| Mốc | Nội dung | Trạng thái |
| --- | --- | --- |
| 1 | Crate `emotion-engine`, tiến trình của dự án, sandbox cho vẽ và biên dịch | Xong trên Linux. Sandbox đã viết, **chưa chạy trên Mac** |
| 2 | Định dạng mới: mẫu crate, clip `Scene`, props, mẫu trong Catalog, thanh chỉnh | Xong. Giao diện đã xem trên Linux ở 1280 × 720 và 860 × 560, chưa qua `cargo xtask verify --ui` trên Mac |
| 3 | Agent viết cảnh, xem khung, nhận lỗi, hoàn tác cùng timeline | Xong phần app. Chưa thử với CLI thật |
| 4 | Chạy [bộ thử](../../spikes/scene-engine/README.md) và các phép thử cảnh trên Mac | Chưa làm |
| 5 | Đưa engine và `rustc` tới máy người dùng | Đã viết: tự cài ở lần mở app đầu tiên. Đã thử trọn luồng trên Linux với gói tạo bằng cùng lệnh. **Chưa thử với một bản phát hành thật** |
| Sau này | Developer ID, notarize, MAC-4 | Dời lại |

## 8. Quyết định còn chờ

- **Bản fframes.** Engine ghim `1.5.1-rc.2` như app. Chỉ nâng cùng bản app, sau khi so lại các dự án mẫu.

**Chưa thử:** 3D, Lottie, âm thanh tạo trong cảnh, video 4K trong cảnh và Mac dùng chip Intel. Mốc 1 cần một ca thử cho từng mục trước khi hứa trong giao diện.
