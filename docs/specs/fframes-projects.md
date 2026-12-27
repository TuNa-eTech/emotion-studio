# Dự án fframes · Timeline kéo thả và cảnh viết bằng Rust

**Đề xuất kiến trúc và kế hoạch triển khai · 27/12/2026 · Emotion Studio cho macOS**

**Mỗi dự án của app là một dự án fframes thật.** Timeline vẫn là dữ liệu để kéo thả ngay lập tức. Cảnh viết bằng Rust dùng được shader, vòng lặp, thư viện và mọi thứ khác của fframes. Người dùng không phải cài Rust.

**Trạng thái** — Chưa có mã sản phẩm. Hướng này đã chạy trong một bản thử trên Linux. Bốn câu hỏi riêng của macOS ở [mục 6](#6-bốn-câu-hỏi-phải-trả-lời-trên-mac) chưa có câu trả lời. Chạy [bộ thử](../../spikes/scene-engine/README.md) trên Mac trước khi bắt đầu mốc 1.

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

**Vị trí và thời gian là dữ liệu. Hình ảnh của một cảnh là code.** Timeline có thêm một loại clip trỏ tới cảnh theo tên:

```json
{
  "start": 60,
  "duration": 120,
  "content": { "Scene": { "name": "bars", "props": { "color": "#fde68a" } } }
}
```

```text
my-video/
├── project.json          timeline, app ghi
├── Cargo.toml            một crate Rust thật
├── src/
│   ├── main.rs           app ghi: nối tên cảnh với hàm
│   └── scenes/bars.rs    người dùng hoặc agent viết
├── media/
├── AGENTS.md
└── .agents/
```

```text
Emotion Studio ──(lệnh: vẽ khung 75)──▶ tiến trình của dự án (sandbox)
      ▲                                   ├─ cảnh của người dùng, khoảng 30 KB
      └──────(vùng nhớ chung: điểm ảnh)───└─ engine dựng sẵn: fframes, Skia, FFmpeg
```

| Thành phần | Vai trò |
| --- | --- |
| **Engine dựng sẵn** | Thư viện động `studio-engine` chứa fframes, Skia, FFmpeg và mã dựng timeline của `emotion-render`. CI build một lần cho mỗi bản app. |
| **Bộ biên dịch đi kèm** | `rustc`, thư viện chuẩn và `rust-lld` đúng phiên bản đã build engine. App gọi thẳng `rustc`, không qua Cargo, nên không tải gói và không chạy `build.rs` lạ. |
| **Tiến trình của dự án** | Chạy lâu dài, nhận số khung và trả điểm ảnh. Panic hay treo chỉ mất tiến trình này. App giữ hình cuối, báo lỗi và chạy lại. |
| **Timeline** | Tiếp tục là `project.json`. Đổi `props`, vị trí hay thời gian chỉ gửi dữ liệu mới, không biên dịch. |

Dự án không có cảnh Rust vẫn dùng bộ dựng trong app như hiện nay. Cả hai đường dùng chung mã của `emotion-render`, nên preview và export không tách thành hai cách vẽ. Trait `Frames` trong [preview.rs](../../crates/render/src/preview.rs) là chỗ nối.

**Phần nâng cao.** `Cargo.toml` là thật nên người biết Rust có thể thêm crate và chạy `cargo run` ngoài app. App không tự build các crate đó ở bản đầu và báo rõ khi một cảnh cần chúng. Mỗi dự án phải khai báo `fframes` trực tiếp, vì macro `svgr!` tìm tên này trong `Cargo.toml`.

**Props.** Cảnh khai báo tên, kiểu và giá trị mặc định của từng thông số để Inspector vẽ ô nhập. Trong lúc kéo, app hiện giá trị mới ngay và ghi một bước hoàn tác khi thả.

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

- **Cảnh Rust có toàn quyền của một chương trình.** Tiến trình của dự án luôn chạy trong sandbox từ chối mặc định: chỉ đọc dự án, engine và thư viện hệ thống, chỉ ghi vào một thư mục tạm, không có mạng, không chạy lệnh. Áp dụng cả với dự án do app tạo.
- **Biên dịch cũng phải nằm trong sandbox.** `include_bytes!` có thể đọc tệp bất kỳ ngay lúc biên dịch và đưa vào hình. `rustc` chỉ được đọc dự án và gói engine. Hồ sơ `compile.sb` của bộ thử chỉ giả lập máy không có Xcode, không đủ cho việc này.
- **Export không ghi thẳng ra đích.** Tiến trình ghi vào thư mục tạm. App kiểm tra rồi mới đặt tệp cạnh đích và thay thế, giữ EXP-01.
- **Tin cậy dự án giữ nguyên ý nghĩa.** Nó chỉ quyết định việc duyệt tin nhắn gửi đi (CHAT-01), không cho phép chạy code ngoài sandbox.
- **Agent được sửa `src/scenes/`**, ngoài `project.json`. App ghi `main.rs` và `Cargo.toml`. Các bước hỏi quyền của CLI giữ nguyên.
- **Không bật bộ mã hóa GPL.** Mẫu dự án gốc của fframes bật `h264` và `libav-agree-gpl`. Mẫu của app bỏ cả hai và dùng VideoToolbox.
- **Engine và `rustc` phải khớp tuyệt đối.** Cả hai được ghim theo bản app và kiểm tra SHA-256. Sau khi app cập nhật, mỗi dự án được biên dịch lại ở lần mở đầu tiên.

## 5. Hành vi cần đạt

| Cho trước | Khi | Kết quả quan sát được | Bằng chứng |
| --- | --- | --- | --- |
| **Bình thường:** dự án mới | Mở thư mục và chạy `cargo run` | Dự án là một crate hợp lệ, vẽ cùng khung hình với app | Kiểm thử thư viện trên thư mục tạm |
| **Bình thường:** clip cảnh có `props.color` | Đổi màu trong Inspector | Hình đổi ngay, không biên dịch, hoàn tác một bước | Kiểm thử `History`, kịch bản Rune |
| **Bình thường:** cảnh nằm dưới clip chữ | Xem trước rồi xuất | Khung xem trước khớp MP4 đã giải mã (VIDEO-01) | Dự án mẫu trong [GOLDEN.md](../../crates/render/GOLDEN.md) |
| **Bình thường:** agent sửa `bars.rs` và timeline trong một lượt | Nhấn ⌘Z một lần | Cả code và timeline trở về trước lượt đó | Kiểm thử `History` với tệp cảnh |
| **Ranh giới:** clip cảnh bắt đầu ở khung 60 | Vẽ khung 60 | Cảnh nhận khung 0 của riêng nó | Kiểm thử `emotion-render` |
| **Ranh giới:** track bị khóa | Agent đổi `props` của clip trên track đó | Bị từ chối, tài liệu không đổi (TL-01) | Kiểm thử `emotion-project` |
| **Ranh giới:** dự án không có cảnh Rust | Mở và xuất | Không tải và không chạy bộ biên dịch | Kiểm thử với gói engine bị thiếu |
| **Lỗi:** code sai cú pháp hoặc sai kiểu | Lưu tệp | Giữ hình của bản chạy được gần nhất. Báo tệp, dòng và nội dung lỗi, agent nhận cùng thông tin | Kiểm thử lỗi biên dịch, kịch bản Rune |
| **Lỗi:** cảnh panic hoặc lặp vô hạn | Vẽ khung đó | App vẫn phản hồi, tiến trình bị dừng, clip hiện trạng thái lỗi. Export dừng và giữ tệp cũ ở đích | Kiểm thử tiến trình, kiểm thử export |
| **Lỗi:** cảnh đọc tệp ngoài dự án hoặc mở mạng | Biên dịch hoặc vẽ | Bị từ chối, không có dữ liệu ra ngoài | Phép thử MAC-2 và một ca `include_bytes!` |
| **Lỗi:** clip trỏ tới cảnh không tồn tại | Mở dự án | Phần còn lại vẫn vẽ, clip báo thiếu cảnh, export bị chặn | Kiểm thử `emotion-render` |

**Khôi phục.** Bước hoàn tác lưu nội dung cũ của tệp cảnh cùng thay đổi timeline. Nếu tệp bị sửa bên ngoài sau bước đó, app hỏi trước khi ghi đè. Bản dựng nằm trong cache và xóa được bất kỳ lúc nào. `Saver` phải ghi xong cả timeline lẫn cảnh trước khi biên dịch.

**Quy tắc cần đổi.** PRJ-01 và AGENTS.md của repo đang yêu cầu đọc được dự án cũ. Mốc 2 sửa hai chỗ này để bắt đầu lại từ định dạng mới, nâng `VERSION`, đổi `assets/` thành `media/` và cập nhật [hướng dẫn trong dự án](../../crates/library/project-template/AGENTS.md).

## 6. Bốn câu hỏi phải trả lời trên Mac

| Mã | Câu hỏi | Đạt khi | Nếu không đạt |
| --- | --- | --- | --- |
| MAC-1 | Biên dịch được khi không có Xcode? | Chương trình liên kết bằng `rust-lld` và chạy được | App yêu cầu cài Xcode Command Line Tools khi tạo cảnh đầu tiên. |
| MAC-2 | Metal và VideoToolbox chạy trong sandbox? | Hình giống lúc không sandbox, bốn phép thoát ra ngoài đều bị chặn | Nới hồ sơ theo nhật ký. Nếu vẫn không được, để cảnh vẽ trong sandbox và app mã hóa. Phương án cuối là hỏi riêng trước khi chạy dự án không do máy này tạo. |
| MAC-3, MAC-4 | App đã ký được chạy file vừa biên dịch? | `.app` tự biên dịch và chạy dự án, cả khi có quarantine | Thử lại quyền của hardened runtime. App hiện chưa có chữ ký nhà phát hành, nên MAC-3 đủ để làm tiếp. MAC-4 phải đạt trước bản phát hành có notarize. |
| MAC-5 | Metal đủ nhanh ở 1080p? | p95 không quá 33,3 ms | Xem trước ở độ phân giải thấp hơn, xuất vẫn đủ nét. Bộ dựng hiện có đã nhận tỷ lệ này. Trên CPU, 540p mất 13 ms (p95). |

Trong bốn câu, chỉ MAC-1 đến MAC-3 có thể đổi kiến trúc. Bộ thử cũng đo tốc độ biên dịch, lỗi có số dòng và việc cô lập cảnh hỏng.

## 7. Các mốc

| Mốc | Nội dung | Xong khi |
| --- | --- | --- |
| 0 | Chạy bộ thử trên Mac, chọn phương án cho từng câu | Có `report.md` và các dự phòng cần dùng được ghi lại ở mục 6 |
| 1 | Crate `studio-engine`, tiến trình của dự án, sandbox cho vẽ và biên dịch | Preview và export một cảnh viết tay qua tiến trình riêng, cảnh hỏng không ảnh hưởng app |
| 2 | Định dạng mới: mẫu crate, clip `Scene`, props, Inspector | Dự án mới chạy được bằng cả app và `cargo run` |
| 3 | Agent viết cảnh, xem khung, nhận lỗi, hoàn tác cùng timeline | Một yêu cầu bằng lời tạo được cảnh mới và hoàn tác bằng một bước |
| 4 | Phân phối engine và `rustc`, ký, cập nhật | Máy Mac chưa cài gì tạo được cảnh. MAC-4 đạt nếu phát hành có notarize |

Mốc 1–4 tác động tới `emotion-project`, `emotion-library`, `emotion-render`, `emotion-agent`, `crates/app`, `xtask` và quy trình phát hành.

## 8. Quyết định còn chờ

- **Tải khi cần hay đóng sẵn trong app?** Đề xuất tải khi tạo cảnh Rust đầu tiên. Ước tính gói nén 170–180 MB, và Studio đã có sẵn cách tải runtime ghim SHA-256 vào thư mục `models`. Đóng sẵn thì dùng được ngay khi không có mạng nhưng mọi người đều phải tải.
- **Bản fframes.** Engine ghim `1.5.1-rc.2` như app. Chỉ nâng cùng bản app, sau khi so lại các dự án mẫu.

**Chưa thử:** 3D, Lottie, âm thanh tạo trong cảnh, video 4K trong cảnh và Mac dùng chip Intel. Mốc 1 cần một ca thử cho từng mục trước khi hứa trong giao diện.
