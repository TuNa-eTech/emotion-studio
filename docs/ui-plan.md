# Plan giao diện: 5 phần chính của Emotion Studio

Nguồn tham chiếu là HyperFrames Desktop 0.1.0 trong `.reference-source/` (bản Electron đã đóng gói) và ảnh chụp màn hình. Các con số về HyperFrames bên dưới đọc từ bundle đó. Khả năng của Rune và fframes được đối chiếu với mã nguồn ở đúng bản đang ghim: Rune `1d1f137`, fframes 1.5.1-rc.2.

Chỉ học ý tưởng và cách tương tác. App này không có giấy phép mở như `packages/studio`, nên không chép code, font (TT Norms, ABC Solar), icon, linh vật hay tên gọi.

## Màn hình đích

```
┌───────────────────────── Header: dự án · Xuất video ─────────────────────────┐
│ 1 Sidebar │ 2 Chat agent        │ 3 Preview             │ 4 Media            │
│ dự án     │ hội thoại, ô nhập   │ khung hình, transport │ tìm, nhập, lưới    │
│           ├─────────────────────┴───────────────────────┴────────────────────┤
│           │ 5 Timeline: thanh công cụ, thước, track, clip                    │
└───────────┴──────────────────────────────────────────────────────────────────┘
```

Hiện có: khung 5 vùng, header, theme sáng và tối. Sidebar, lưu file, undo, timeline, sửa trên preview, media, âm thanh, xuất video, chat với agent và các trang cạnh sidebar đã chạy. Chữ trong app là tiếng Anh; các nhãn tiếng Việt trong plan này chỉ để mô tả.

## Ý tưởng đáng học

1. **Một tài liệu, một đường sửa.** Người dùng và agent cùng sửa dự án qua một lịch sử. Mỗi lượt chạy của agent là một bước hoàn tác được cả cụm, và lịch sử ghi rõ ai sửa.
2. **Khóa timeline khi agent đang sửa**, để hai bên không ghi đè nhau.
3. **Panel tự co theo luật cố định**, không cho kéo thả tự do. Thiếu chỗ thì panel gập thành dải hẹp, preview luôn còn chỗ.
4. **Nền giấy sáng, sân khấu đen.** Khung hình là vùng tối duy nhất nên mắt luôn về đó.
5. **Nút bị tắt nói lý do**, ví dụ "Chọn một clip để cắt" hoặc "Đưa playhead vào trong clip để cắt".
6. **Panel trống chỉ ra việc tiếp theo**, ví dụ "Thả video, ảnh hoặc âm thanh vào đây".

## Quyết định kỹ thuật

| Vấn đề | Chọn | Lý do |
| --- | --- | --- |
| Timeline | Tự vẽ và tự xử lý kéo; chỉ mượn phép tính zoom và vạch thước của Rune | Widget `Timeline` vẽ clip thành hình khối: không có chỗ cho tên, ảnh thu nhỏ hay sóng âm; thước ghi `30f` thay vì `00:01`. `TimelineState` chỉ kéo một clip mỗi lần và giữ một bản sao của clip, nên bỏ luôn ở giai đoạn 3 |
| Bố cục | Hàm thuần tính bề rộng + tay kéo, không dùng `Dock` | Vị trí panel cố định, và hàm thuần thì test được |
| Undo | Ngăn xếp `Arc<Project>` kèm nhãn và người sửa | Dự án chỉ là dữ liệu nhỏ, không cần tính thao tác ngược |
| Tỉ lệ khung | Một `Composition<W, H>` cho mỗi tỉ lệ: 16:9, 9:16, 1:1, 4:5 | fframes lấy kích thước lúc biên dịch |
| Âm thanh preview | `AudioMixer` của fframes đẩy vào `AudioOutput` của Rune | Cùng bộ trộn với lúc xuất file, nên nghe giống nhau. Không dùng `MultiTrackMixer` vì sẽ thành hai bộ trộn |
| Ảnh thu nhỏ | `FrameRender` thu nhỏ, cho cả clip đồ họa lẫn media | Một đường vẽ cho mọi loại, và đúng hình trong video. `ThumbnailStripPool` cần tự viết bộ giải mã |
| Video trong preview | Bản nhẹ 540p toàn keyframe; xuất file dùng file gốc | File gốc rớt 14–33% khung hình khi có nhát cắt (đo ở giai đoạn 0) |
| Agent | Chạy CLI `claude` có sẵn trên máy, trao đổi bằng `stream-json` | HyperFrames làm đúng cách này; không phải giữ khóa API |

Hai crate mới, đều không phụ thuộc Rune: `crates/library` (dự án và file media trên đĩa) và `crates/agent` (chạy CLI, đọc luồng sự kiện).

## Giai đoạn 0: thử hai rủi ro (đã xong)

Đo bằng bản release trên MacBook M1, màn hình 60 Hz. Bản thử timeline đã được thay bằng `cargo pacing`, đo trên timeline thật; bản thử clip video đã được thay bằng `crates/render/examples/media.rs`, đo trên code thật.

### Timeline tự vẽ: đạt

10 track, 200 clip có tên và ảnh thu nhỏ, mỗi clip là một phần tử Rune. Ngưỡng là 16 ms mỗi khung hình.

| Thao tác | CPU p95 | Trễ trong cửa sổ thật (2 lần đo × 300 khung) |
| --- | --- | --- |
| Cuộn | 1,2 ms | 1 |
| Zoom, bắt đầu khi thấy cả 200 clip | 2,1 ms | 3 |
| Kéo clip qua các track | 0,9 ms | 7 |

Không cần phương án dự phòng `canvas_live`. Hai điều mang sang giai đoạn 3:
- Không dùng `truncate()` cho tên clip. Nó dàn lại chữ ở mỗi bước zoom, làm p95 lên 22 ms và trễ 99 trên 300 khung hình. Để mép clip che phần chữ thừa.
- Clip đang kéo phải vẽ trên cùng. Bản thử vẽ theo thứ tự danh sách nên nó chui xuống dưới clip khác.

### Clip video trong preview: file gốc không đạt, bản nhẹ đạt

Ngưỡng là rớt không quá 1% khung hình. Bản nhẹ là H.264 960 × 540, khung hình nào cũng là keyframe.

| Nguồn | Phát một đoạn | Cắt mỗi giây | Tua lùi, p95 | Tải lại sau khi sửa, p50 |
| --- | --- | --- | --- | --- |
| 1080p30 | 0% | 14% | 146 ms | 124 ms |
| 1080p60 | 1,5% | 30% | 291 ms | 155 ms |
| 4K30 HEVC | 1,3% | 33% | 384 ms | 154 ms |
| Bản nhẹ 540p | 0% | 2,5% | 16 ms | 34 ms |
| Bản nhẹ 540p, chung bộ giải mã | – | 0% | 9 ms | 33 ms |

- fframes mở một bộ giải mã riêng cho mỗi `Clip`, nên mỗi nhát cắt phải mở lại file. Đọc bằng `Frame::video_frame_at` thì các đoạn của một file dùng chung một bộ.
- Tua lùi chậm vì phải giải mã lại từ keyframe trước đó.
- `PreviewEngine` tạo lại `Previewer` sau mỗi lần sửa, tức là đóng mọi bộ giải mã.

**Chốt:** preview đọc bản nhẹ bằng `video_frame_at`; xuất file đọc file gốc. Chưa thử: tạo bản nhẹ ngay trong app, và preview video cùng timeline trong một cửa sổ.

## Giai đoạn 1: khung 5 vùng (đã xong)

**Làm**
- `theme.rs`: bộ màu sáng từ `Kit::from_palette`, nền giấy, thẻ bo 20, khoảng cách 14, sân khấu đen, một màu nhấn của riêng mình. Theme tối dùng cùng tên màu.
- `layout.rs`: hàm thuần nhận kích thước cửa sổ và trạng thái gập, trả về bề rộng từng vùng.
- Tách `view.rs` thành `ui/{header,sidebar,chat,preview,media,timeline}.rs`, cập nhật `rune.toml` để vẫn hot-patch được.
- Header nằm trong thanh tiêu đề: tên dự án, nút Xuất video. Cần đổi `AppSpec` sang `App::titlebar`.
- Nhớ bề rộng và trạng thái gập bằng `rune::prefs`. Cửa sổ mặc định tăng lên 1440 × 900.

**Luật bố cục** (theo HyperFrames)

| Vùng | Mặc định | Tối thiểu | Tối đa | Khi gập |
| --- | --- | --- | --- | --- |
| Chat | 24% cửa sổ | 280 | 720 | dải 44 |
| Media | 20% cửa sổ | 268 | 620 | dải 44 |
| Preview | phần còn lại | 200 | – | không gập |
| Timeline | 34% chiều cao phần thân | 160 | chừa chỗ cho preview | gập còn thanh công cụ |

Ở bố cục mặc định, giữ Preview rộng tối thiểu 360, tự thu sidebar rồi mới gập panel ít được ưu tiên. Khi kéo thủ công có thể thu Preview còn 200. Nếu người dùng vừa mở media thì chat nhường chỗ, nên bấm mở panel nào panel đó luôn hiện. Cửa sổ nhỏ nhất là 860 × 560 để luật này luôn đúng.

Theme đi theo hệ thống. Nút chọn sáng hoặc tối nằm trong Cài đặt ở giai đoạn 2.

**Xong khi:** test của `layout.rs` qua ở các cỡ 1024, 1280, 1440 và 1920; `cargo snap` cho thấy đủ 5 vùng ở cả hai theme; phát và kéo clip vẫn chạy như trước. Vùng chưa có tính năng hiện trạng thái trống thật, không có dữ liệu giả.

**Kết quả:** phát 8 giây trong cửa sổ thật, 4 trên 5 lần không rớt khung hình nào; lần đầu rớt 2 trên khoảng 240.

## Giai đoạn 2: dự án, undo và Sidebar (phần 1) (đã xong)

Đứng trước các phần khác vì timeline, media và chat đều cần dự án lưu được và hoàn tác được.

**Tài liệu (`crates/project`)**
- Thêm `version`, `size`; track thêm `hidden`, `muted`, `locked`. `assets` để sang giai đoạn 5, vì chưa có gì dùng nó để biết cần lưu những gì.
- `fade` tách thành `[vào, ra]`, nếu không thì cắt đôi clip sẽ làm hình mờ đi ở chỗ cắt.
- Enum `Edit` (đặt, cắt đôi, xóa, thêm clip, đổi track, sửa nội dung…) với một hàm `apply`. Mọi thay đổi đi qua đây, thay cho việc UI gọi thẳng `place_clip`.
- `History`: undo, redo, nhãn, người sửa (`You` hoặc `Agent`).
- `proptest`: chuỗi `Edit` bất kỳ rồi undo hết phải về đúng bản đầu.

**Lưu trữ (`crates/library`)**
- Nằm trong `~/Movies/Emotion Studio`. Tên thư mục không đổi khi đổi tên dự án.
- Mỗi dự án là một thư mục: `project.json`, `assets/`, `.cache/`. Tự lưu sau khi ngừng sửa, ghi file tạm rồi đổi tên.

**Sidebar**
- Dự án mới, tìm kiếm, danh sách dự án (ảnh nhỏ, tên, tuổi: `15h`, `1d`, `1mo`), ghim, đổi tên, nhân bản, chuyển vào Thùng rác, Cài đặt. Gập thành dải icon.
- Dùng `Sidebar`, `SidebarRow`, `Menu` có sẵn trong `rune-kit`.

**Xong khi:** tạo, sửa, thoát và mở lại vẫn còn nguyên; ⌘Z và ⇧⌘Z chạy với mọi thao tác kéo.

**Kết quả:** thử trong cửa sổ thật, sửa rồi thoát ngay vẫn lưu kịp. Phát 8 giây ba lần không rớt khung hình nào.

## Giai đoạn 3: Timeline (phần 5) (đã xong)

**Nhìn**
- Thước theo `mm:ss`. Clip bo 8: dải tên đen cao 16, bên dưới là ảnh thu nhỏ. Sóng âm của clip âm thanh để sang giai đoạn 5, khi nhập được âm thanh.
- Đầu track có nút ẩn và tắt tiếng. Cuối track có nút `+`.

**Thao tác**
- Chọn một hoặc nhiều clip, kéo, cắt mép, cắt đôi, xóa, đóng khoảng trống, menu chuột phải.
- Clip đang kéo luôn nằm trên cùng.
- Kéo nhiều clip: cả nhóm dời cùng một độ lệch, và là một bước undo.
- Bắt dính và dồn clip bật/tắt được. Zoom bằng thanh trượt, vừa khung, phóng tới vùng chọn.

| Phím | Việc | Phím | Việc |
| --- | --- | --- | --- |
| Space | Phát / dừng | S | Cắt tại playhead |
| ← → | Lùi / tới 1 khung hình | V / B | Công cụ chọn / cắt |
| ⇧← ⇧→ | Lùi / tới 10 khung hình | N | Bật tắt bắt dính |
| J K L | Tua lùi, dừng, tua tới | Z | Phóng tới vùng chọn |
| I / O | Điểm vào / ra | ⌫ | Xóa clip đang chọn |

**Xong khi:** dựng lại được demo chỉ bằng timeline, từng bước undo được, và `--bench` vẫn cho kết quả như giai đoạn 0.

**Kết quả** (`cargo pacing`, 10 track, 200 clip, 2 lần đo × 300 khung hình):

| Thao tác | Trễ | Giai đoạn 0 |
| --- | --- | --- |
| Cuộn | 5 | 1 |
| Zoom | 1 | 3 |
| Kéo clip qua các track | 1 | 7 |

- Phát 8 giây ba lần không rớt khung hình nào.
- Sắp xếp, cắt, dồn, nhân bản và undo chạy đúng. Chưa dựng lại được demo từ dự án trống, vì tới giai đoạn 5 mới có cách thêm clip mới.
- Độ dài video giờ luôn bằng điểm cuối của clip cuối cùng.

## Giai đoạn 4: Preview và Xuất video (phần 3) (đã xong)

**Preview**
- Sân khấu đen, thanh tua mỏng, nút phát, `00:00 / 01:31`, toàn màn hình. Số liệu khung hình chuyển vào menu dành cho lập trình.
- Nút tỉ lệ khung nằm riêng. Menu `⋯`: chất lượng xem (đủ, 1/2, 1/4; file xuất luôn đủ nét), lưới, vùng an toàn của TikTok, Reels và Shorts.
- Bấm vào phần tử để chọn, đồng bộ với timeline; kéo để di chuyển, kéo góc để đổi cỡ. `render` trả khung bao của từng clip để UI không phải tự đo chữ.
- Nhấp đúp vào chữ để sửa; màu và cỡ chữ nằm trên một thanh nổi nhỏ.

**Xuất video**
- Dialog Rune mở từ Header, Command Palette hoặc Chat, giữ bố cục Media và Focus. Cột trái có ảnh từ playhead và thông số, cột phải có tên, thư mục, độ phân giải và chất lượng. Cửa sổ hẹp dùng một cột cuộn giữa tiêu đề và hàng nút.
- [Bảng kích thước](../README.md#xuất-video) có 480p, 720p, 1080p, 2K, 1440p và 4K. Cấu hình lưu theo cạnh ngắn và tên mức chất lượng. Giá trị cũ `size = 2` vẫn là 4K.
- Mỗi lần xuất giữ một bản dựng. `RenderOptions.frame_range` chọn khoảng [In, Out) trên trục thời gian gốc cho cả hình và tiếng. `FFramesLogger` báo số frame, `AbortSignal` yêu cầu hủy. Có thể ẩn dialog để dựng tiếp hoặc mở lại từ Header.
- Kiểm tra thư mục, xung đột tên và dung lượng trên worker. Chỉ đưa file hoàn chỉnh vào đích. Hỗ trợ giữ cả hai bản, thay thế có xác nhận, thử lại, mở video và hiện trong Finder.

**Xong khi:** `cargo measure` vẫn cho thấy preview khớp file xuất ở cả 4 tỉ lệ; hủy giữa chừng không để lại file hỏng.

**Kết quả**
- Preview khớp file xuất ở cả 4 tỉ lệ, 13/13 khung hình lấy mẫu mỗi tỉ lệ.
- Hủy hoặc đóng app giữa chừng không để lại gì, và file cũ cùng tên còn nguyên: video được ghi vào file tạm cạnh đích rồi mới đổi tên.
- Phát 8 giây ba lần rớt 2, 0 và 0 khung hình. Timeline 200 clip trễ nhiều nhất 6 trên 300.
- Đổi tỉ lệ khung thì phần tử giữ khoảng cách tới tâm, không tự co lại, nên phần ở rìa có thể ra ngoài khung.
- Đổi font nhúng từ DM Sans sang Inter: DM Sans thiếu 89 chữ tiếng Việt, gõ "Việt" ra ô trống.
- Lề vùng an toàn lấy từ các trang tổng hợp luật quảng cáo, chưa đối chiếu với tài liệu gốc. Số của TikTok kém chắc nhất vì mỗi nguồn một khác.

## Giai đoạn 5: Media và âm thanh (phần 4) (đã xong)

**Panel**
- Media ở bên phải Preview và giữ nguyên vị trí khi mở Export. Dưới 360 px, ba nguồn nằm trên một hàng. Từ 360 px, thanh chọn nguồn rộng 88 px nằm dọc cạnh lưới. Mỗi nguồn giữ riêng tìm kiếm, bộ lọc và vị trí cuộn.
- **Project** nhập file hoặc thư mục từ Finder, hỗ trợ chọn nhiều file, sắp xếp theo tên, lần nhập hoặc số lượt dùng. Thư mục là nhãn trong dự án. Kéo để di chuyển file hoặc thư mục, xóa thư mục để đưa nội dung lên cấp cha. Xóa file đang dùng cần xác nhận, track khóa chặn thao tác này.
- **Library** tổng hợp file còn tồn tại trên máy theo mã nội dung, ưu tiên bản của dự án đang mở. Có thể lọc theo dự án nguồn. Khi dùng, file được nhập vào dự án đích và tính lại thời lượng theo fps của dự án đó.
- **Catalog** gồm 8 mẫu ngoại tuyến thuộc Titles, Lower Thirds, Backgrounds và Overlays. Mỗi mẫu có bản Mint và Coral. Mẫu dùng nhiều được xếp trước. Nền được chèn dưới các track hiện tại, các mẫu khác được chèn phía trên. Một lần hoàn tác gỡ toàn bộ lớp vừa chèn.
- Chọn ô rồi nhấn `Space` hoặc bấm nút mắt để mở trình xem riêng. Hai phím mũi tên đổi mục, `Esc` để đóng. Thêm vào Chat giữ mã file hoặc bản chụp các lớp của mẫu trong tin nhắn nháp. Người dùng tự gửi tin nhắn.
- Ô media có ảnh thu nhỏ, tên cắt giữa (`google-ai-foru...403.png`), thời lượng, và nhãn "Trong video" tính từ các clip đang dùng.
- Kéo vào timeline hoặc bấm đúp để thêm tại playhead. File bị mất hiện "Không tìm thấy" kèm nút tìm lại.

**Phần dưới**
- Dự án v3 lưu cây thư mục trong `folders.paths` và vị trí theo mã file trong `folders.members`. Dự án v1 và v2 mở với cây rỗng. Thay đổi thư mục đi qua lịch sử chỉnh sửa và giữ nguyên đường dẫn vật lý.
- Lưới dùng `virtual_rows`. Các ô trong vùng nhìn thấy yêu cầu ảnh thu nhỏ từ luồng nền, giữ tối đa 128 ảnh. Trình xem dùng `PreviewEngine` riêng. Mẫu dùng chung hàm tạo lớp cho ảnh thu nhỏ, trình xem và timeline.
- `Project` thêm `assets`. `Content` thêm `Image`, `Video`, `Audio` với điểm bắt đầu trong file gốc và âm lượng. `library` chép file vào `assets/`, tránh trùng bằng mã băm.
- Khi có âm thanh, `PreviewEngine` lấy đồng hồ từ `AudioOutput` thay cho `Instant`, để hình theo tiếng.
- Tắt tiếng, âm lượng, fade; sóng âm bằng `WaveformBuilder`.
- Tạo bản nhẹ 540p ở nền khi nhập video, lưu trong `.cache/`, khoảng 90 MB mỗi phút video. Trong lúc chờ, preview dùng file gốc và ô media hiện tiến độ. Việc đầu tiên của giai đoạn là thử tạo bản này bằng chính fframes (`EncoderOptions::gop_size`) để không cần lệnh `ffmpeg`.
- Khi dừng hình, preview vẽ lại khung đó từ file gốc cho nét.
- Tránh tải lại `Previewer` khi chỉ đổi vị trí hoặc nội dung clip, nếu 33 ms mỗi lần sửa vẫn gây khựng.

**Xong khi:** nhập một video, một ảnh và một bản nhạc, dựng rồi xuất; video có 8 nhát cắt phát rớt không quá 1% khung hình; hình và tiếng lệch không quá một khung hình.

**Kết quả** (bản release trên MacBook M1; video thử 1080p 60 giây)
- Nhập video, ảnh và nhạc rồi xuất ra một file MP4 có đủ hình và tiếng.
- 8 nhát cắt kèm nhạc, phát 8 giây trong cửa sổ: rớt 0 khung hình. Hình trễ hơn tiếng nhiều nhất 10–23 ms trong 9 trên 10 lần đo, một lần 35 ms; một khung hình là 33 ms. Số này tính tới lúc khung hình vẽ xong, chưa đo bằng camera và micro. Ngay sau khi mở app thì có lúc chậm hơn: một lần đo rớt 3 khung hình và trễ 91 ms.
- Bản nhẹ tạo bằng chính fframes: 4 giây cho 60 giây video, khoảng 68 MB mỗi phút. Vẽ khung hình ở nhát cắt: chậm nhất 13 ms, so với 219–301 ms từ file gốc.
- Sau mỗi lần sửa, khung hình đầu mất trung vị 14 ms, chậm nhất 54 ms. Chưa cần tránh tải lại `Previewer`.
- Sóng âm tự tính (100 giá trị mỗi giây, lưu trong `.cache/`), không dùng `WaveformBuilder`, để `render` không phụ thuộc Rune.

**Giới hạn**
- Cả file âm thanh được giải mã vào bộ nhớ, khoảng 23 MB mỗi phút.
- Chỉ có tiếng ở tốc độ thường; phát lùi hay nhanh thì im lặng.
- Xóa media khỏi dự án không xóa file trong `assets/`, để còn hoàn tác được.
- Mỗi clip video chỉ có một ảnh thu nhỏ, lặp lại theo chiều dài.
- "Tìm lại" chỉ nhận đúng file đã mất, so bằng mã băm.

## Giai đoạn 6: Chat agent (phần 2) (đã xong)

Đã chốt: dùng CLI của Claude, Codex và Antigravity có sẵn trên máy, như app tham chiếu.

**Cách chạy**
- `crates/agent` chạy `claude`, `codex` hoặc `agy` trong thư mục dự án, mỗi lượt một tiến trình, và nối phiên cũ. Agent chỉ được sửa trong thư mục đó; không dùng chế độ bỏ qua quyền.
- Agent sửa `project.json`. App kiểm tra rồi mới nhận: hợp lệ thì preview đổi ngay, sai thì giữ bản cũ và báo lỗi lại cho agent.
- Một CLI nhỏ cho agent: `check` (kiểm tra tài liệu) và `still` (xuất một khung hình để agent tự xem kết quả).
- Trong lúc chạy thì khóa timeline. Cả lượt là một bước undo.

**Giao diện**
- Tin nhắn Markdown (bật feature `markdown` của `rune-kit`), các bước làm gập lại được, nút xuống cuối.
- Ô nhập: `+` để đính kèm, `@` để nhắc tới file, Enter để gửi, nút dừng. Tin gửi khi đang chạy được xếp hàng.
- Thẻ "Đến lượt bạn" khi agent cần hỏi hoặc xin quyền.
- Chân panel: model, mức suy nghĩ, phần ngữ cảnh đã dùng. Thiếu CLI hoặc chưa đăng nhập thì hiện hướng dẫn.

**Xong khi:** "đổi tiêu đề thành X và cho hiện sớm hơn 1 giây" làm đúng, một lần ⌘Z trả lại tất cả, và một `project.json` hỏng không làm mất dữ liệu.

**Kết quả**
- Claude (Haiku, Opus) và Antigravity làm đúng yêu cầu thử trên máy thật, và một lần hoàn tác trả lại cả lượt. Một lượt Claude mất khoảng 10–15 giây, Antigravity khoảng 50 giây.
- File hỏng thì app giữ bản còn tốt và nhờ agent sửa lại, nhiều nhất 2 lần.
- Đã thử Antigravity ghi ra ngoài thư mục và ghép lệnh khác vào `studio`: đều bị từ chối.
- `studio still` nhờ app vẽ hộ khi sandbox của agent chặn GPU.

**Giới hạn**
- Codex chưa chạy thử một lượt thật, vì CLI trên máy chưa đăng nhập. Mới thử sandbox, danh sách model và cách đọc tham số; phần đọc sự kiện dựa trên mẫu viết tay.
- Chỉ Claude hỏi và xin phép được. Codex và Antigravity bị từ chối luôn khi làm việc ngoài phạm vi.
- Antigravity báo số token nhưng không báo giới hạn; Codex không báo số nào dùng được.
- Khi agent đang chạy thì không chuyển dự án được.

## Không làm trong plan này

Chia sẻ và đồng bộ cloud, cộng đồng, đăng lên mạng xã hội, tín dụng và gói trả phí, avatar và giọng nói AI, bài học, linh vật. Trang đăng video mới có giao diện (giai đoạn 7). Storyboard, phụ đề, keyframe, hiệu ứng và chỉnh màu để sau khi 5 phần chạy ổn.

## Giai đoạn 7: Sidebar đầy đủ và các trang (phần giao diện đã xong)

Theo sidebar của nguồn tham chiếu, bỏ "Learn" và "Gói và credits".

**Chạy thật**
- Danh sách dự án: ghim, thư mục, lưu trữ, 5 cách sắp xếp, kéo để đổi thứ tự hoặc thả vào thư mục, thẻ xem nhanh khi dừng chuột.
- Mỗi hàng báo agent đang làm, đang chờ trả lời hay đã xong, và phần trăm xuất video. Dự án đang mở có từ 2 cuộc chat trở lên thì hiện chúng bên dưới.
- Menu dự án: đổi tên, nhân đôi, hoàn tác lần sửa cuối của agent, ghim, lưu trữ, chuyển thư mục, hiện trong Finder, chép đường dẫn, bỏ vào Thùng rác.
- Home (mô tả video rồi giao cho agent), All projects, Import projects, Settings, bảng lệnh ⌘K. Phím ⌘N, ⌘O, ⌘, và ⇧⌘S.

**Mới có giao diện**, nút tắt và có dòng "Not available yet": Inspirations, Publish (lịch tháng và số liệu), đăng nhập và mời người vào workspace.

[Brand kits và Chat](specs/brand-kits.md) đã có [luồng lưu, áp dụng và kiểm tra tại máy](../README.md#brand-kits). Inspirations và Publish cần dịch vụ bên ngoài, nên phải hỏi chủ dự án trước.

Creative DNA đã có [quy trình tạo bằng Chat, duyệt phiên bản và dùng lại trong dự án](../README.md#creative-dna). Xem [thiết kế và phạm vi triển khai](specs/creative-dna.md).

## Giai đoạn 8: Trỏ vào element để nhờ agent sửa (đã xong)

- Element đang chọn hiện thành chip trên ô nhập và đi kèm tin nhắn. Chip luôn khớp vùng chọn; nút × bỏ chọn. Từ 2 element trở lên thì preview và chip có cùng số, để viết được "cho 1 to hơn 2".
- Phím `A` hoặc nút "Ask" trên thanh của element mở ô hỏi ngay trên preview. Enter gửi ngay, ⌘Enter đưa vào danh sách chờ, Esc đóng.
- Danh sách chờ gửi nhiều yêu cầu trong một lượt, một bước undo. Nó được lưu cùng cuộc chat; lượt hỏng thì các tin còn xếp hàng về lại đây.
- Agent đang chạy vẫn chọn và hỏi được trên preview. Kéo, sửa và timeline vẫn khóa.
- Element, vị trí, điểm bấm và playhead được ghi lại lúc gửi. Trước đây chúng được đọc khi lượt bắt đầu, nên tin xếp hàng có thể sửa nhầm clip.
- `studio still 75 --around CLIP` cho agent nhìn gần một element. Agent tự gọi khi cần; app không chụp sẵn mỗi lần gửi.

**Kết quả:** Claude làm đúng ba lượt thử trong cửa sổ thật: hai element theo số, một tin xếp hàng sau khi đã chọn element khác, và ba yêu cầu gửi chung. Mỗi lượt hoàn tác bằng một lần ⌘Z. Chưa thử tính năng này với Codex và Antigravity.

## Giai đoạn 9 · Preview và góp ý bằng hình ảnh

- Thanh công cụ 44 px gồm Select, Comment, Draw, tỷ lệ hiển thị, ẩn góp ý và Focus. Thanh tua và cụm điều khiển có tổng chiều cao 58 px. Tại 1440 × 900, Preview mặc định rộng 516 px. Khi khung thấp, Draw dành một dải riêng cho thanh bút.
- `Canvas` dùng chung phép chiếu `Fit` cho lớp, khung chọn, thao tác thu phóng và nét. Tọa độ nét và ghim nằm trong khoảng 0–1 theo kích thước video. Mỗi bản vẽ giữ tối đa 64 nét, mỗi nét tối đa 2.048 điểm. Lịch sử nét độc lập với lịch sử chỉnh video.
- Mỗi cuộc trò chuyện giữ riêng ghi chú, thẻ nháp, chữ đang nhập và yêu cầu chờ. Khi đọc Chat cũ, các yêu cầu chờ thuộc cuộc đang mở. Mỗi tin đã gửi giữ bản sao tại thời điểm gửi. Sau lỗi, các yêu cầu có góp ý trở lại danh sách chờ người dùng gửi lại.
- Khi dừng, chỉ nhận tọa độ khi hình và khung bao khớp phiên bản dự án và số khung. Chụp PNG trên luồng nền khi tạo thẻ. `studio annotation ID` trả đường dẫn ảnh có đánh dấu. Nếu ảnh thiếu, mô tả gửi đi vẫn có khung, fps, lớp, tọa độ và hướng mũi tên. Khi nội dung đổi, kiểm tra ảnh cũ qua hình thu nhỏ trong ghi chú.
- Khi phát, các dấu trên video tạm ẩn. Phần nghe thử chỉ chỉnh tín hiệu ra loa. Các dấu, tốc độ và âm lượng nghe thử đều nằm ngoài `project.json`.
- Xem [hướng dẫn thao tác](../README.md#góp-ý-trực-tiếp-trên-preview). Trong lúc agent chạy, người dựng có thể thêm thẻ vào tin tiếp theo. Chỉnh hướng một lượt đã bắt đầu vẫn là việc riêng.

## Settings trong Rune

- `Page::Settings` thay sidebar dự án bằng danh mục. Từ 760 điểm hiển thị hai cột. Dưới ngưỡng đó dùng menu cạnh ô tìm kiếm. Mỗi nhóm có vùng cuộn riêng. Danh sách trong `settings.rs` cung cấp tên, từ khóa và đích đến cho tìm kiếm. Dữ liệu người dùng nằm ngoài chỉ mục.
- General, Editing và Export dùng lại trạng thái của trình dựng. Mã mục gần nhất và thư mục xuất cố định dùng `settings-section` và `export-fixed-folder`. Lỗi lưu có thể thử lại. Storage đo và dọn bản xem trước bằng worker, xác minh lại từng tệp đã được duyệt trước khi xóa.
- Chat agents chỉ kiểm tra CLI theo yêu cầu. Local models dùng chung bộ tải lúc khởi động và có thể hủy từng gói. Voice & Audio tải danh sách khi người dùng kết nối hoặc làm mới, tự mã hóa khóa trên máy và cho chọn nhiều model. Trên Mac, người dùng có thể chuyển khóa cũ từ Keychain một lần. Mỗi lượt dùng một model đang chọn. Nghe thử cần xác nhận, phát lại dùng bản tạm trên máy. Chuyển mục xóa phần khóa vừa gõ. Trở lại Review vẫn cần người dùng duyệt từng lượt.
- Shortcuts nhóm phím theo phạm vi. About lấy phiên bản gói khi biên dịch và mở giấy phép ngay trong ứng dụng. Xem [hướng dẫn Settings](../README.md#tùy-chỉnh-emotion-studio).

## Thứ tự và phụ thuộc

```
0 thử rủi ro → 1 khung → 2 dự án + undo + sidebar ─┬→ 3 timeline ─┬→ 5 media → 6 chat
                                                   └→ 4 preview  ─┘
```

Mỗi giai đoạn là một PR chạy được. Giai đoạn 3 và 4 làm song song được sau giai đoạn 2. Sau mỗi giai đoạn, cập nhật các mục "Not built yet" và "Not decided" trong `CLAUDE.md`.
