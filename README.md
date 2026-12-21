# Emotion Studio

App desktop làm video, viết bằng Rust. [fframes](https://github.com/dmtrKovalenko/fframes) lo phần dựng hình và xuất file, [Rune](https://github.com/anomalyco/rune) lo phần giao diện.

> **Đây là bản thử.** Mục đích là kiểm tra xem fframes và Rune có ghép được với nhau không. Hiện chỉ chạy trên macOS.

## Làm được gì

- **Media → Project** nhập video, ảnh (cả HEIC) và âm thanh. Bấm `+` để chọn file, bấm hình thư mục để nhập cả cây thư mục hoặc thả từ Finder. Dùng `Folders` để sắp xếp theo thư mục và `All media` để tìm trên toàn dự án.
- **Media → Library** tìm và dùng lại file từ các dự án trên máy. Khi bạn thêm file vào dự án, timeline hoặc Chat, app chép file còn thiếu vào dự án hiện tại. Các bản trùng nội dung hiện chung một ô.
- **Media → Catalog** có 8 mẫu, mỗi mẫu có hai biến thể Mint và Coral. Bấm mũi tên để đổi biến thể, bấm `+` để chèn các lớp chữ và hình có thể sửa riêng. `⌘Z` hoàn tác cả lần chèn.
- Chọn một ô rồi nhấn `Space` để xem riêng. Dùng `←` và `→` để đổi mục, `Space` để phát hoặc tạm dừng, `Esc` để đóng. Bấm đúp để thêm tại vạch phát, kéo vào Preview hoặc thả vào vị trí trên timeline. Nút Chat đưa mục đã chọn vào tin nhắn nháp.
- Với file, giữ `⌘` để chọn thêm, `Shift` để chọn một dải hoặc `⌘A` để chọn tất cả kết quả. Xóa file đang dùng cần xác nhận số clip bị ảnh hưởng. Có thể hoàn tác bằng `⌘Z`.
- Nghe tiếng khi phát. Chỉnh âm lượng, hiện dần và tắt dần của clip bằng nút loa trên timeline; clip có sóng âm.
- Xem trước trong cửa sổ hoặc toàn màn hình (`F`). Focus giữ Chat và Preview cạnh nhau. Cuộn hoặc chụm hai ngón để phóng to, giữ `Alt` và kéo để di chuyển khung, nhấn `0` để vừa khung. Nút `⋯` cho phép đổi tốc độ, âm lượng nghe thử và đặt lại bố cục.
- Đổi tỉ lệ khung: 16:9, 9:16, 1:1, 4:5. Phần tử giữ nguyên khoảng cách tới tâm khung.
- Sửa ngay trên hình khi đang dừng: bấm để chọn, kéo để di chuyển, kéo góc để đổi cỡ, bấm đúp vào chữ để sửa. Thanh nhỏ cạnh phần tử đổi màu và cỡ chữ. Phần tử trên track đã khóa thì bấm xuyên qua.
- Lưới và vùng an toàn của TikTok, Reels, Shorts, trong nút `⋯`.
- Xuất MP4 ở 720p, 1080p hoặc 4K, có tiến độ và nút hủy. File chỉ xuất hiện khi đã xong.
- Dựng trên timeline: clip có tên và ảnh thu nhỏ; kéo một hay nhiều clip, cắt mép, cắt đôi, nhân bản, xóa, đóng khoảng trống. Chuột phải lên clip, track hay thước để mở menu.
- Bật tắt bắt dính và dồn clip. Ẩn, tắt tiếng, khóa, đổi tên, thêm và xóa track.
- Kéo khoảng hở giữa các panel để đổi cỡ, bấm nút ở góc panel để thu gọn. App nhớ lại cho lần mở sau.
- Tạo, tìm, ghim, đổi tên, nhân bản dự án, hoặc chuyển vào Thùng rác. Mọi thay đổi được tự lưu.
- Hoàn tác và làm lại từng bước.
- Sắp xếp dự án ở sidebar: ghim, thư mục, lưu trữ, kéo để đổi thứ tự. `⌘K` để tìm dự án hoặc chạy lệnh. Trang Home tạo video mới từ một câu mô tả; Import projects chép dự án từ thư mục khác vào.
- Nhờ agent sửa video trong panel Chat: Claude, Codex hoặc Antigravity, dùng CLI và tài khoản có sẵn trên máy bạn. Gõ `@` để nhắc tới clip hay media, `+` để thêm file. Timeline khóa trong lúc agent sửa, và một lần `⌘Z` trả lại cả lượt.
- Giao diện sáng, tối, hoặc theo hệ thống (nút ở góc dưới bên trái).

Có thể thêm chữ và hình khối qua mẫu trong Catalog hoặc nhờ agent tạo riêng. Codex chưa được thử với tài khoản thật. Brand kits, Creative DNA, Inspirations và Publish mới có giao diện. Tiếng chỉ phát ở tốc độ thường.

Dự án được tự lưu trong `~/Movies/Emotion Studio`, mỗi dự án một thư mục. Lần đầu mở, app tạo sẵn một dự án mẫu dài 10 giây.

## Góp ý trực tiếp trên Preview

Dừng video, dùng `,` và `.` để đi từng khung. Đồng hồ hiển thị phút, giây và số khung trong giây. Ở 30 fps, `00:02:15` là khung 75.

- **Select** (`V`) chọn một lớp. Giữ `⌘` hoặc `Shift` để chọn nhiều lớp, kéo từ chỗ trống để khoanh vùng, bấm chuột phải để chọn lớp bị che. Bấm **Add to chat** để giữ nguyên vùng chọn khi tua tiếp. Trên thanh hẹp, dùng biểu tượng bong bóng thoại. Phím `A` mở Ask nhanh, `Enter` gửi ngay và `⌘Enter` gom yêu cầu để gửi sau.
- **Comment** (`C`) ghim vào hình. `Shift+Enter` xuống dòng, `Enter` thêm bình luận vào bản nháp. Nếu đã đặt đầu và cuối đoạn bằng `I` và `O`, bật **I/O** trong ô bình luận để gắn cho cả đoạn.
- **Draw** (`D`) vẽ bút tự do, mũi tên, chữ nhật hoặc ellipse. Bấm chấm màu hoặc số cạnh nó để đổi màu và độ dày. Dùng tẩy để bỏ từng nét, `⌘Z` và `⇧⌘Z` để hoàn tác hoặc làm lại. Bấm **Add to chat** để gom các nét vào một thẻ.
- Bấm ghim, dấu trên thanh tua hoặc thẻ trong Chat để xem lại. **Notes** liệt kê góp ý theo thời gian và lọc những việc chưa xử lý. Có thể sửa nội dung, đánh dấu đã xử lý, mở lại hoặc xóa. Nút × ở thẻ nháp chỉ gỡ thẻ khỏi tin sắp gửi.

Có thể gom nhiều thời điểm cùng file Media và mẫu Catalog trong một tin. Viết yêu cầu rồi **Send** trong Chat. Góp ý nằm trong `chat.json` của dự án, ảnh tham chiếu trong `.annotations/`. Video xuất, ảnh bìa và `studio still` luôn dùng hình dựng gốc.

## Cài đặt

Cần [Rust qua rustup](https://rustup.rs) và [Homebrew](https://brew.sh). Mọi lệnh đều chạy qua cargo:

```sh
cargo xtask setup       # thư viện cho fframes, CLI `rune` đúng revision đang pin, công cụ dev
cargo xtask setup-hot   # tuỳ chọn: Dioxus CLI 0.7.10 để `cargo xtask dev` vá code nóng
```

Đúng phiên bản Rust sẽ được tự tải theo `rust-toolchain.toml`.

## Chạy

```sh
cargo xtask dev   # rune dev: sửa thân hàm thì app cập nhật ngay, sửa khác thì tự build và mở lại
cargo studio      # bản release, dùng để đánh giá độ mượt; `cargo studio -- --autoplay` để phát ngay
```

Lần build đầu mất nhiều phút vì phải tải FFmpeg, Skia và build Rune. Gõ `cargo xtask` để xem mọi lệnh.

Khi chỉ sửa logic, không cần mở app: `bacon` chạy lại clippy mỗi lần lưu, `bacon document` chạy test của crate `project` trong vài giây.

| Phím | Tác dụng |
| --- | --- |
| `Space` | Phát hoặc dừng |
| `←` `→` hoặc `,` `.` | Lùi hoặc tiến một khung hình; thêm `⇧` thì 10 khung (chỉ phím mũi tên) |
| `J` `K` `L` | Phát lùi, dừng, phát tới. Bấm `J` hay `L` thêm lần nữa để nhanh gấp đôi |
| `I` `O` | Đặt đầu và cuối vùng phát lặp |
| `S` | Cắt clip đang chọn tại vạch phát; không chọn gì thì cắt mọi clip dưới vạch |
| `V` `B` | Công cụ chọn, công cụ cắt |
| `F` | Toàn màn hình, `Esc` để thoát |
| `N` | Bật tắt bắt dính, cả trên timeline và trên hình. Giữ `⌥` khi kéo để tạm bỏ qua |
| `⇧` khi kéo góc | Giữ tỉ lệ của hình khối |
| `Z` | Phóng tới clip đang chọn |
| `⌫` | Xóa clip đang chọn |
| `⌘A` `⌘D` | Chọn hết, nhân bản |
| `⌘Z` và `⇧⌘Z` | Hoàn tác và làm lại |

## Bản build từ CI

Mỗi lần push, GitHub Actions build bản tối ưu trên macOS và đóng gói bằng `rune bundle`. Tải `.dmg` hoặc `.zip` ở mục **Artifacts** của lần chạy trong tab Actions. Bản này chỉ ký ad-hoc, nên lần đầu mở cần chuột phải > Open, hoặc chạy `xattr -dr com.apple.quarantine "Emotion Studio.app"`.

## Đo tốc độ và xuất thử

```sh
cargo measure
```

Để đo với video của bạn: `cargo run --release -p emotion-render --example media -- FILE...`.

`cargo measure` đo thời gian vẽ khung hình, xuất dự án mẫu ở cả 4 tỉ lệ ra `out/demo-*.mp4`, rồi so hình xem trước với từng file.

Kết quả trên Apple M1, 1080p, 30 fps:

| Phép đo | Kết quả |
| --- | --- |
| Vẽ một khung hình | trung vị 2,5 ms, 95% dưới 2,9 ms |
| Tua nhảy | trung vị 2,5 ms, chậm nhất 3,7 ms |
| Xuất 300 khung hình | 1,1 đến 1,9 giây, tùy tỉ lệ |
| Xem trước so với file xuất | 13/13 khung hình lấy mẫu khớp số thứ tự, ở cả 4 tỉ lệ |
| Phát 8 giây trong cửa sổ app | bỏ 0 đến 2 khung hình trên khoảng 240 |

Dòng cuối đo bằng `cargo playback`: app tự phát 8 giây, in kết quả rồi thoát. `cargo pacing` đo tương tự cho timeline 200 clip khi cuộn, zoom và kéo.

## Cấu trúc

| Crate | Vai trò |
| --- | --- |
| `crates/project` | Dữ liệu dự án: track, clip, nội dung. Không phụ thuộc giao diện hay fframes. |
| `crates/render` | Vẽ dự án bằng fframes, cho cả xem trước và xuất file. |
| `crates/library` | Dự án trên đĩa: mỗi dự án một thư mục, kèm file media đã nhập. |
| `crates/agent` | Chạy CLI của Claude, Codex, Antigravity và đọc những gì chúng làm. |
| `crates/app` | Cửa sổ Rune: chat, xem trước, media, timeline, xuất file. |
| `xtask` | Các lệnh phát triển nhiều bước: `cargo xtask`. |

Chi tiết kiến trúc và các giới hạn của fframes, Rune nằm trong [CLAUDE.md](CLAUDE.md).

## Giấy phép bên thứ ba

Font Inter đi kèm dùng giấy phép [SIL Open Font License](crates/render/assets/Inter-OFL.txt). Icon là [Phosphor Icons](https://phosphoricons.com), giấy phép [MIT](crates/app/assets/phosphor/LICENSE).
