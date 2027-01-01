# Emotion Studio

App desktop làm video, viết bằng Rust. [fframes](https://github.com/dmtrKovalenko/fframes) lo phần dựng hình và xuất file, [Rune](https://github.com/anomalyco/rune) lo phần giao diện.

> **Đây là bản thử.** Có gói tải về cho Mac Apple Silicon, Mac Intel, Windows x64 và Linux x64. Xem [yêu cầu hệ thống và giới hạn](docs/cross-platform.md).

## Làm được gì

- **Media → Project** nhập video, ảnh (cả HEIC, SVG), âm thanh, font (TTF, OTF, TTC, WOFF, WOFF2) và mọi loại file khác (văn bản, PDF, Office, ZIP, PSD…), trừ file ẩn. Nhấp đúp vào font để dùng cho chữ đang chọn; file khác gắn được vào Chat để agent đọc. Bấm `+` trên thanh Media rồi chọn **Import files…** để nhập tệp, **Import folder…** để nhập cả cây thư mục hoặc **New folder** để tạo thư mục trong dự án. Bạn cũng có thể kéo thả từ Finder. Dùng `Folders` để sắp xếp theo thư mục và `All media` để tìm trên toàn dự án.
- **Font** lấy thẳng từ Google Fonts hoặc từ máy, không cần tài khoản. Chọn chữ rồi bấm nút font trên thanh công cụ, hoặc bấm `+` trên thanh Media rồi chọn **Add fonts…**. Nút **Typography** chỉnh độ đậm, giãn chữ, giãn dòng, tự xuống dòng, viền và bóng. Trong Chat, bạn chỉ cần nói “đổi tiêu đề sang font viết tay có tiếng Việt, viền trắng”; agent tự tìm, tải và áp dụng font miễn phí.
- **Media → Library** tìm và dùng lại file từ các dự án trên máy. Khi bạn thêm file vào dự án, timeline hoặc Chat, app chép file còn thiếu vào dự án hiện tại. Các bản trùng nội dung hiện chung một ô.
- **Media → Catalog** có 8 mẫu, mỗi mẫu có hai biến thể Mint và Coral. Bấm mũi tên để đổi biến thể, bấm `+` để chèn các lớp chữ và hình có thể sửa riêng. `⌘Z` hoàn tác cả lần chèn.
- Chọn một ô rồi nhấn `Space` để xem riêng. Dùng `←` và `→` để đổi mục, `Space` để phát hoặc tạm dừng, `Esc` để đóng. Bấm đúp để thêm tại vạch phát, kéo vào Preview hoặc thả vào vị trí trên timeline. Nút Chat đưa mục đã chọn vào tin nhắn nháp.
- Với file, giữ `⌘` để chọn thêm, `Shift` để chọn một dải hoặc `⌘A` để chọn tất cả kết quả. Xóa file đang dùng cần xác nhận số clip bị ảnh hưởng. Có thể hoàn tác bằng `⌘Z`.
- Nghe tiếng khi phát. Chỉnh âm lượng, hiện dần và tắt dần của clip bằng nút loa trên timeline; clip có sóng âm.
- Xem trước trong cửa sổ hoặc toàn màn hình (`F`). Focus giữ Chat và Preview cạnh nhau. Cuộn hoặc chụm hai ngón để phóng to, giữ `Alt` và kéo để di chuyển khung, nhấn `0` để vừa khung. Nút `⋯` cho phép đổi tốc độ, âm lượng nghe thử và đặt lại bố cục.
- Đổi tỉ lệ khung: 16:9, 9:16, 1:1, 4:5. Phần tử giữ nguyên khoảng cách tới tâm khung.
- Sửa ngay trên hình khi đang dừng: bấm để chọn, kéo để di chuyển, kéo góc để đổi cỡ, bấm đúp vào chữ để sửa. Thanh nhỏ cạnh phần tử đổi màu và cỡ chữ. Phần tử trên track đã khóa thì bấm xuyên qua.
- Lưới và vùng an toàn của TikTok, Reels, Shorts, trong nút `⋯`.
- [Xuất video](#xuất-video) MP4 trên máy, từ 480p đến 4K. Có thể xuất toàn bộ hoặc một đoạn và tiếp tục dựng trong khi xuất.
- Dựng trên timeline: clip có tên và ảnh thu nhỏ; kéo một hay nhiều clip, cắt mép, cắt đôi, nhân bản, xóa, đóng khoảng trống. Chuột phải lên clip, track hay thước để mở menu.
- Bật tắt bắt dính và dồn clip. Ẩn, tắt tiếng, khóa, đổi tên, thêm và xóa track.
- Kéo khoảng hở giữa các panel để đổi cỡ, bấm nút ở góc panel để thu gọn. App nhớ lại cho lần mở sau.
- Tạo, tìm, ghim, đổi tên, nhân bản dự án, hoặc chuyển vào Thùng rác. Mọi thay đổi được tự lưu.
- Hoàn tác và làm lại từng bước.
- Sắp xếp dự án ở sidebar: ghim, thư mục, lưu trữ, kéo để đổi thứ tự. `⌘K` để tìm dự án hoặc chạy lệnh. Trang Home tạo video mới từ một câu mô tả; Import projects chép dự án từ thư mục khác vào.
- **Chat** dùng được khi ngắt mạng. Gõ @ để ghim tài nguyên, # để chọn khả năng của agent và / để mở lệnh. Xem [cách dùng Chat, công cụ local và quyền kết nối](#chat).
- Giao diện sáng, tối, hoặc theo hệ thống (nút ở góc dưới bên trái).

Có thể thêm chữ và hình khối qua mẫu trong Catalog hoặc nhờ agent tạo riêng. Codex chưa được thử với tài khoản thật. [Brand kits](#brand-kits) đã dùng được trên máy. Inspirations và Publish mới có giao diện. Tiếng chỉ phát ở tốc độ thường.

Dự án được tự lưu trong `~/Movies/Emotion Studio`, mỗi dự án một thư mục. Lần đầu mở, app tạo sẵn một dự án mẫu dài 10 giây.

## Đăng nhập

Bấm **Sign in** ở cuối sidebar. Studio mở trình duyệt tới trang đăng nhập và hiện một mã. Đăng nhập, kiểm tra mã trên trang giống mã trong app rồi bấm **Approve**. Trang tự mở lại Studio, và Studio báo **You’re signed in** sau vài giây. Trình duyệt có thể hỏi trước khi mở app; từ chối thì vẫn đăng nhập được. Đăng xuất bằng cách bấm vào email ở sidebar hoặc trong **Settings → General**. Dự án vẫn ở trên máy, có đăng nhập hay không.

Phiên đăng nhập được mã hóa trong `~/Library/Application Support/com.etech.emotionstudio/accounts/studio/`, cùng cách với API key. Khi phát triển, đặt `EMOTION_STUDIO_API=http://localhost:8787` để dùng API trên máy. Link `emotionstudio://` chỉ hoạt động với bản đóng gói `.app` nằm ngoài thư mục tạm. Bản chạy bằng Cargo vẫn đăng nhập được mà không cần link.

## Tùy chỉnh Emotion Studio

Mở **Settings** từ sidebar, nhấn `⌘,` hoặc chọn Settings trong `⌘K`. Nhấn `⌘F` rồi thử gõ “phụ đề”, “phu de”, “2K”, “API key” hoặc “⌘K”. Dùng ↑ ↓ và Return để đến dòng cần chỉnh. Esc đóng xác nhận, xóa tìm kiếm rồi quay về trang trước. Studio ghi tùy chọn trên máy. Nếu ghi lỗi, sửa quyền lưu và bấm **Retry** trong Settings.

- **General** chọn System, Light hoặc Dark. **Reset layout** chỉ đặt lại các panel sau khi xác nhận.
- **Editing** dùng chung chất lượng Preview, lưới, vùng an toàn, chiều cao track, snapping và ripple với trình dựng. Chất lượng xem độc lập với chất lượng video xuất.
- **Export** dùng chung độ phân giải và chất lượng với hộp thoại xuất. **Last used** tìm trong năm đích xuất thành công gần nhất rồi đến Movies. **Fixed folder** giữ thư mục chỉ định. Khi ổ đĩa vắng mặt, hãy kết nối lại hoặc chọn đích khác. Đổi mặc định giữ nguyên thư mục đã chọn tay và bản xuất đang chạy.
- **Storage** mở thư viện trong Finder, chọn thư mục tạm và đo dung lượng. Bấm **Review…** để xem số bản xem trước có thể tạo lại và dung lượng trước khi xác nhận dọn. Studio kiểm tra lại các tệp của dự án đã đóng, bỏ qua liên kết và các bản thiếu nguồn. Lần mở dự án sau, Studio tạo lại bản xem trước khi cần.
- **Shortcuts** tra cứu phím theo khu vực. **About** hiển thị phiên bản để sao chép, kiến trúc máy và giấy phép.
- **Chat agents**, **Local models** và **Voice & Audio** quản lý công cụ. Nếu bước Review báo thiếu thành phần, bấm **Settings…** để tới đúng mục, sau đó **Back to review** để tự chạy lại. Chọn agent và model trò chuyện ngay cạnh dấu **+** trong Chat.

## Xuất video

1. Bấm **Export video** trên thanh trên cùng, tìm Export bằng `⌘K` hoặc duyệt bước Export trong Chat. Hộp thoại hiển thị một khung hình, thời lượng, kích thước và âm thanh của bản xuất.
2. Giữ **Entire timeline** để xuất cả video. Muốn lấy một đoạn, đánh dấu In và Out trên timeline rồi chọn **Range → In / Out**. Mã thời gian hiển thị phút, giây và frame. Video lấy từ frame In đến ngay trước frame Out.
3. Đặt tên, dùng **Browse…** chọn thư mục hoặc chọn một trong năm thư mục gần đây. App tự thêm `.mp4`. Nếu trùng tên, **Keep both** thêm số vào tên mới. **Replace** chỉ thay file cũ sau khi xuất thành công.
4. Chọn độ phân giải và chất lượng. **Draft** cho file nhẹ, **Balanced** là mặc định, **High** tăng bitrate để giữ chi tiết. Dung lượng hiển thị là ước tính theo bitrate mục tiêu.
5. Bấm **Export video**. Bấm **Run in background** hoặc `Esc` để tiếp tục dựng bản hiện tại. Giữ Studio mở và giữ các file nguồn tại chỗ. Bấm tiến độ trên thanh trên cùng để xem lại, hủy hoặc mở file đã xuất trong Finder.

| Mức | 16∶9 | 9∶16 | 1∶1 | 4∶5 |
|---|---|---|---|---|
| 480p | 854 × 480 | 480 × 854 | 480 × 480 | 480 × 600 |
| 720p | 1280 × 720 | 720 × 1280 | 720 × 720 | 720 × 900 |
| 1080p | 1920 × 1080 | 1080 × 1920 | 1080 × 1080 | 1080 × 1350 |
| 2K | 2048 × 1152 | 1152 × 2048 | 1152 × 1152 | 1152 × 1440 |
| 1440p | 2560 × 1440 | 1440 × 2560 | 1440 × 1440 | 1440 × 1800 |
| 4K / 2160p | 3840 × 2160 | 2160 × 3840 | 2160 × 2160 | 2160 × 2700 |

File MP4 dùng H.264 với fps của dự án và AAC 48 kHz khi có âm thanh. Render đọc file gốc theo bản dựng lúc bấm xuất. Lưới, vùng an toàn, nhận xét và nét vẽ góp ý trên Preview chỉ hiện khi dựng.

## Góp ý trực tiếp trên Preview

Dừng video, dùng `,` và `.` để đi từng khung. Đồng hồ hiển thị phút, giây và số khung trong giây. Ở 30 fps, `00:02:15` là khung 75.

- **Select** (`V`) chọn một lớp. Giữ `⌘` hoặc `Shift` để chọn nhiều lớp, kéo từ chỗ trống để khoanh vùng, bấm chuột phải để chọn lớp bị che. Bấm **Add to chat** để giữ nguyên vùng chọn khi tua tiếp. Trên thanh hẹp, dùng biểu tượng bong bóng thoại. Phím `A` mở Ask nhanh, `Enter` gửi ngay và `⌘Enter` gom yêu cầu để gửi sau.
- **Comment** (`C`) ghim vào hình. `Shift+Enter` xuống dòng, `Enter` thêm bình luận vào bản nháp. Nếu đã đặt đầu và cuối đoạn bằng `I` và `O`, bật **I/O** trong ô bình luận để gắn cho cả đoạn.
- **Draw** (`D`) vẽ bút tự do, mũi tên, chữ nhật hoặc ellipse. Bấm chấm màu hoặc số cạnh nó để đổi màu và độ dày. Dùng tẩy để bỏ từng nét, `⌘Z` và `⇧⌘Z` để hoàn tác hoặc làm lại. Bấm **Add to chat** để gom các nét vào một thẻ.
- Bấm ghim, dấu trên thanh tua hoặc thẻ trong Chat để xem lại. **Notes** liệt kê góp ý theo thời gian và lọc những việc chưa xử lý. Có thể sửa nội dung, đánh dấu đã xử lý, mở lại hoặc xóa. Nút × ở thẻ nháp chỉ gỡ thẻ khỏi tin sắp gửi.

Có thể gom nhiều thời điểm cùng file Media và mẫu Catalog trong một tin. Để giữ góp ý trên máy, lưu trong **Notes**. Để nhờ agent xử lý, gửi tin kèm góp ý qua Chat. Góp ý nằm trong `chat.json` của dự án, ảnh tham chiếu trong `.annotations/`. Video xuất, ảnh bìa và `studio still` luôn dùng hình dựng gốc.

## Brand kits

Mở **Brand kits** ở thanh bên để lưu nhận diện và dùng lại giữa các dự án. Các thao tác tạo, kiểm tra, xem trước và áp dụng đều chạy trên máy khi không có CLI.

1. Chọn **New brand kit**, đặt tên và **Save draft**. **Add item** cho nhập nhóm, vai trò, màu `#RRGGBB`, cỡ chữ theo phần trăm cạnh ngắn, tọa độ tâm theo phần trăm khung hình và ghi chú. Điều kiện có dạng `key=value`, mỗi dòng một điều kiện. **Add PNG logo** sao chép logo vào thư viện. Hoặc chọn chữ, hình màu hay ảnh PNG trên timeline, dùng **⌘K → Save to brand kit** rồi chọn kit đích. Kiểm tra các thuộc tính trước khi chọn **Save version**.
2. Ở dự án mới, chọn phụ đề rồi gõ `@` và tên kit trong Chat. Hoặc mở **Brand kits → Use v1**. Studio mở màn hình riêng cho lần dùng này. **Use for this project** ghim phiên bản làm mặc định cho **⌘K → Apply brand** và **Check brand**. Lưu phiên bản mới không tự đổi dự án đã ghim. **Unpin** giữ nguyên video đã dựng.
3. Chọn vùng, khoảng In/Out, track hoặc cả dự án. Chỉ bật **Text position** khi muốn dời chữ. Nhập ngữ cảnh như `language=vi, background=dark`. Tỷ lệ khung lấy từ dự án. Loại mục không cần dùng nếu có nhiều logo hay nhiều màu cùng khớp. Mọi lớp chữ trong phạm vi đều có thể bị tác động, gồm cả tiêu đề. Kiểm tra từng dòng trong **Review changes**, chọn **Preview** rồi **Apply**. Một lần ⌘Z hoàn tác nhóm sửa.
4. **Check brand** kiểm tra thuộc tính đã chọn, ban đầu không chọn sửa dòng nào. Chọn dòng để sửa, dùng **Keep for project** để giữ ngoại lệ hoặc **Restore** để gỡ. Ngoại lệ áp dụng cho thay đổi đó trong phiên bản và dự án hiện tại. Logo được nhận diện theo nội dung file trên timeline. Logo đã ghép vào footage và nhận xét định tính cần người xem.
5. **Start with chat** tạo nháp mới. **Chat** trong kit cho đề xuất thay đổi nháp. **Chat** ở màn hình dùng kit chỉ đề xuất các mục và thuộc tính trên đích đã chọn. Dùng `@` để giới hạn mục, `#` để chọn mục tiêu. Xem **What will be sent** trước khi **Allow once**. Duyệt hoặc loại từng gợi ý trước khi cập nhật nháp. Trong dự án, xem lại các thay đổi trước khi áp dụng.

Chat Brand Kit dùng **Emotion**, Claude hoặc Codex ở chế độ chỉ xử lý văn bản. Khi mở bên cạnh trình dựng, chat còn gửi thông tin thời gian và vùng chọn đã duyệt. Lịch sử của phiên này không được lưu. CLI có thể gửi văn bản đã duyệt tới nhà cung cấp và dùng hạn mức tài khoản. Quyền tin cậy của dự án không tự duyệt lượt này. Không gửi file logo hay lời thoại tự động. Chat thông thường trong Editor giữ quyền riêng. Kit, phiên bản, ngoại lệ và lịch sử chat của nháp nằm dưới `.brand-kits` của thư viện. [Phạm vi và cách đánh giá](docs/specs/brand-kits.md) phân biệt các chức năng hiện có với kế hoạch sau bản thử.

### Quản lý kit trong Chat

Gõ `/brand` trong Chat của Editor và chọn lệnh. Chọn **Start with chat** để tạo kit hoặc **Edit draft → Chat** để sửa. Ví dụ với một kênh cà phê, thử từng lượt sau.

| Việc cần làm | Nhắn trong Chat của nháp |
| --- | --- |
| Tạo | “Đặt tên kit Mây Coffee. Thêm mục Caption màu #FDE123, cỡ 5,5% cạnh ngắn. Giữ đúng cách viết Mây Coffee.” |
| Đọc | “Liệt kê các kiểu chữ dành cho video dọc và chỉ ra điều kiện còn thiếu.” |
| Sửa | “Đổi Caption sang #336699, dùng lại font của Title, xóa tọa độ đã lưu. Giữ các mục khác.” Chọn cả hai mục nếu giới hạn bằng `@`. |
| Xóa | “Xóa mục Caption cũ.” Kiểm tra dòng **Remove item** trong đề xuất trước khi chấp nhận. |

Trong Chat của nháp, mở **/ Commands** khi ô nhập trống hoặc gõ riêng một lệnh rồi chọn **Open action**. **Chat context** cho biết những mục nào đang được chọn. Các lệnh này chạy cục bộ.

- `/new` mở nháp mới, `/list` mở thư viện, `/publish` yêu cầu xác nhận lưu phiên bản. Có thể dùng **Manage kit → Edit details** để sửa tên và thẻ, **Edit** để sửa hoặc **Remove → Remove item** để xác nhận xóa từng mục khỏi nháp.
- `/history` xem dự án đã ghim và so sánh từng bản với nháp. **Replace draft** thay cả phần chưa xuất bản. Trong dự án đang ghim bản cũ, chọn **Review v…** rồi **Use for this project** để chuyển phiên bản. Xem lại thay đổi trước khi áp dụng vào timeline.
- `/variant` tạo biến thể liên kết từ bản đã lưu, `/copy` tạo bản độc lập. `/sync` cập nhật biến thể. Bấm **Keep local** để đổi sang **Use incoming** cho từng xung đột, sau đó chọn **Update draft**.
- `/delete` mở xác nhận đưa kit vào thùng rác. `/trash` hoặc **Brand kits → Trash → Restore** khôi phục kit và quyền truy cập của những dự án đã ghim. Xóa kit không xóa các clip đã dựng.
- `/sources` lấy mẫu màu. Chọn PDF có mã hex dạng chữ trong 50 trang đầu hoặc video để lấy màu trong tối đa 5 phút đầu. Với HTTPS công khai, **Fetch once** gửi một yêu cầu tới trang đã chọn, chỉ đọc mã hex trong HTML/CSS nội tuyến. Dùng URL trực tiếp, không tham số hoặc chuyển hướng. Kiểm tra nguồn và chọn từng màu. **Add and chat** giới hạn lượt hỏi tiếp theo vào các mẫu đã chọn.
- `/share` xuất bản đã lưu thành tệp JSON tối đa 64 MiB. Kiểm tra quyền phân phối font, logo và nội dung ghi chú. Gói bỏ lịch sử Chat, thông tin nguồn riêng, liên kết gốc và ghim dự án. **Import kit** tạo một nháp độc lập từ gói tin cậy.

Chọn **Add item → Attach font** để thêm TTF hoặc OTF có quyền sử dụng. **Protected spelling** dùng để cảnh báo khác biệt chữ hoa và chữ thường theo thời gian. Trong Editor, chọn `@Mây Coffee`, đặt phạm vi rồi mở **Chat** và thử “Kiểm tra font và cách viết Mây Coffee trong đoạn này, giữ nguyên vị trí.” Studio kiểm tra chữ trên máy, báo ký tự thiếu trong font và để người dựng quyết định sửa. Không tự dịch hoặc thay lời thoại.

## Creative DNA

Mở **Creative DNA**. Chọn **New Creative DNA** để tự viết quy tắc, **Start with chat** để bắt đầu cùng trợ lý hoặc **From project** để lấy thông tin từ dự án đang mở. Khi tạo thủ công hoặc qua Chat, nhập tên rồi xác nhận. **Cancel** sẽ không tạo hồ sơ. Trong thư viện, tìm theo tên, quy tắc, ngôn ngữ hoặc thẻ. **Manage** cho phép sửa thông tin, nhân bản, xem phiên bản, lưu trữ và xóa. Chọn **Archived → Restore** để đưa hồ sơ trở lại. Khi xóa vĩnh viễn, kiểm tra các dự án bị gỡ ghim trước khi xác nhận.

Trong **Chat**, bấm **Refine style**, **Find conflicts** hoặc **Create variants** để điền câu hỏi mẫu rồi sửa tùy ý. Chọn **# Goal** để đặt mục tiêu và **@ Sources** để chọn các quan sát đã đánh dấu ở **Sources**. Kiểm tra **What will be sent** trước khi cho phép gửi. Chat này chỉ gửi văn bản qua **Emotion**, Claude hoặc Codex. Antigravity vẫn dùng được ở Editor. Dịch vụ của CLI có thể nhận văn bản đã duyệt và tính vào hạn mức tài khoản.

1. Chọn **Edit details** để đặt tên và ngôn ngữ video. Tạo nhóm bất kỳ bằng **Add group**, thêm quy tắc với **Add rule**. Dùng **Manage** trên nhóm để đổi tên, di chuyển, gộp hoặc xóa. Chọn **Edit** trên từng quy tắc và đặt mức ưu tiên **Must**, **Prefer** hoặc **Avoid**. Ví dụ quy tắc “Cho thấy độ sánh trên thìa” dùng điều kiện `dish=sauce`. Có thể dùng `aspect=in:9:16,4:5` hoặc `duration=range:10..45` tính bằng giây. Mỗi điều kiện một dòng.
2. Trong **Try a brief**, nhập mỗi trường hợp trên một dòng, ví dụ `dish=sauce, aspect=9:16`. Xem mục khớp, mục thiếu dữ kiện và xung đột. Chọn **Save cases** để lưu. Dùng **Run**, **Edit** hoặc **Remove** ở từng dòng trong **Saved cases**, hoặc **Run saved cases** để thử cả bộ với biến thể. **Review** cho phép bỏ từng thay đổi trước khi áp dụng vào nháp. Chọn **Save version** để dùng bản đó trong dự án.
3. Trong **Home** có thể chọn DNA trước khi bấm **Make it**. Trong Chat dự án, gõ `@` tìm DNA, kiểm tra quy tắc và chọn **Use once** hoặc **Use for this project**. Mở lại thẻ để sửa ngoại lệ, bỏ qua một lượt hoặc gỡ ghim. Bản ghim giữ nguyên khi hồ sơ có phiên bản mới.
4. Dùng `⌘K` → **Save as Creative DNA** để lấy dữ liệu từ vùng đang chọn hoặc toàn dự án. Trong **Sources**, chọn **Add note** để ghi chú thủ công. Có thể nhập nguồn và cặp thuộc tính, giá trị. Dùng **Edit** hoặc **Remove** trên từng quan sát. Chọn các quan sát cần giữ, bấm **Propose rules** và duyệt, hoặc thảo luận qua Chat. Có thể chọn video trên máy để ước tính nhịp cắt và màu trung bình bằng FFmpeg. App lấy mẫu 4 hình/giây trong tối đa 5 phút đầu mỗi video. Kết quả là gợi ý có mốc nguồn. Các tệp gốc không được tải lên.
5. **Check against rules** đối chiếu dự án với bản nháp. Các thuộc tính số và màu hỗ trợ kiểm tra gồm `font_size`, `color`, `volume`, `clip_seconds`, `aspect` và `text_lines` (đếm xuống dòng có sẵn). Có thể chọn sửa màu, cỡ chữ và âm lượng trên clip trọn vẹn, chưa khóa. Hoàn tác một lần cho nhóm sửa. Quy tắc cảm xúc và ngữ nghĩa cần người dùng xem lại.
6. **Turn on suggestions** cho phép ghi nhận các lần chỉnh tay màu, cỡ chữ, âm lượng hoặc tỉ lệ trong dự án ghim DNA đó. Có thể bỏ qua lần sửa tiếp theo, gỡ từng gợi ý hoặc tắt tính năng. Gợi ý chỉ trở thành quy tắc sau khi duyệt. **Manage & history** cho phép xem, khôi phục, nhân bản, tách biến thể và cập nhật bản gốc có xem trước.

Hồ sơ, phiên bản, lịch sử Chat và quan sát nằm trong `.creative-dna` của thư viện trên máy. Bản sao hoặc dự án nhập vào không tự nhận ghim. Xóa một DNA không xóa các tin nhắn đã gửi, dữ liệu dịch vụ bên ngoài hoặc thay đổi đã dựng. Xem [kế hoạch và phạm vi kiểm thử](docs/specs/creative-dna.md).

## Chat

[Xem cách kiểm thử bằng dịch vụ mô phỏng và đánh giá ẩn danh](docs/emotion-measure.md). Chưa có kết quả so sánh chất lượng giữa các agent.

Chọn **Emotion**, **Claude**, **Codex** hoặc **Antigravity** cạnh dấu **+** trong ô nhập. Để dùng Emotion, đăng nhập bằng tài khoản Pro hoặc Trial còn lượt và đủ tín dụng. Không cần cài CLI. Chat dự án, Creative DNA và Brand Kit dùng chung hạn mức tin nhắn Trial. Trước khi gửi, xem mức tín dụng tối đa trong danh sách model. Sau mỗi lượt, kể cả khi câu trả lời bị ngắt, xem chi phí thực tế ngay trong Chat. Nếu dịch vụ từ chối mở lượt, bạn không mất tín dụng.

Với agent cá nhân, dùng tài khoản của CLI tương ứng. Bấm **Default model** hoặc tên model bên cạnh agent để chọn model và mức suy luận mà CLI hỗ trợ. Studio nhớ lựa chọn riêng cho từng agent. Lần đầu mở danh sách hoặc khi bấm **Refresh models**, Studio có thể gọi CLI để kiểm tra. CLI có thể sửa tệp dự án và gửi dữ liệu đến nhà cung cấp, có thể phát sinh phí. Timeline khóa trong lúc agent chỉnh sửa.

**Always allow** ở đầu khung Chat mặc định bật và dùng chung cho Emotion, Claude, Codex và Antigravity trong dự án này. Khi bạn nhấn gửi, agent đã chọn có thể bắt đầu làm ngay. Agent có thể sửa dự án, gửi dữ liệu cho nhà cung cấp và dùng dịch vụ trả phí. Lần đầu dùng Emotion, bạn vẫn cần xác nhận việc chia sẻ dữ liệu và sử dụng tín dụng.

AI có thể tự tạo, sửa, đổi tên và dọn bản nháp trong dự án đang mở. Studio giới hạn công việc theo thư mục dự án, bảo vệ tư liệu gốc và lịch sử Chat. Muốn dùng tệp từ dự án khác, hãy nhập tệp đó vào dự án đang mở. Các tệp trong thư mục `drafts/` chỉ nằm ở dự án gốc. Khi nhân bản dự án hoặc hoàn tác trên timeline, Studio không sao chép hay khôi phục các tệp đó.

Nếu agent cần thêm quyền, chọn **Allow once** để đồng ý cho thao tác đó hoặc **Don't allow** để từ chối. Chỉ khi bạn bấm **Show details**, Chat mới hiện câu lệnh hoặc đường dẫn đầy đủ.

Tắt **Always allow** trong Chat hoặc **Settings → Chat agents** để duyệt từng tin. Tin chưa chạy sẽ trở về danh sách chờ. Lượt đang chạy vẫn tiếp tục cho đến khi hoàn tất hoặc bạn nhấn **Stop**. Khi Studio hỏi, chọn **Allow once** để gửi một lượt hoặc **Always allow** để gửi và bật lại cho dự án này.

Studio nhớ lựa chọn theo từng thư mục dự án trên máy, kể cả khi bạn đã tắt **Trust this project** ở phiên bản cũ. Dự án chưa có lựa chọn và bản sao bắt đầu với **Always allow** bật. Nếu thư mục dự án bị thay thế, Studio dừng Chat. Hãy sao chép tin đang soạn trước khi khởi động lại Studio. Nếu tệp Chat được chép từ dự án khác hoặc chưa có thông tin phiên trên máy, Studio giữ nội dung trò chuyện và bắt đầu phiên CLI mới. Khi mở lại cuộc trò chuyện còn yêu cầu chờ, bạn sẽ xem lại các yêu cầu đó trước khi gửi chung.

Trong **Settings → Chat agents**, bấm **Check** để kiểm tra từng agent. Khi cần cài đặt hoặc đăng nhập, mở **Setup instructions** để xem hướng dẫn. Kiểm tra một CLI vẫn giữ nguyên agent đang chọn. Nếu agent chưa sẵn sàng, yêu cầu chờ trong Chat để bạn gửi lại.

Gõ yêu cầu bình thường, ví dụ “Chia clip đang chọn ở vạch phát và hạ nhạc nền xuống 35%”. Agent CLI có thể gọi `studio tools list` và `studio tools run` để kiểm tra và chỉnh sửa dự án. Agent tự chọn công cụ theo yêu cầu, vùng chọn và các thẻ đã ghim. Các chỉnh sửa trực tiếp của agent cùng một lượt có thể hoàn tác bằng ⌘Z. Agent tự tạo âm thanh và đưa vào timeline. Xuất video và tải tệp lên dịch vụ để chép lời hoặc căn lời vẫn cần duyệt.

Bôi đen chữ bất kỳ trong Chat rồi nhấn ⌘C để copy, ⌘A để chọn cả câu trả lời. Khi không bôi đen chữ, ⌘C vẫn copy clip. Mỗi lượt có nút **Copy answer**, copy ra chữ thường, không kèm ký hiệu Markdown. Code, JSON và lệnh được gập trong **Technical details**. Lời thoại, phụ đề hoặc tiêu đề agent viết sẵn hiện đầy đủ kèm nút copy riêng. Bấm vào một bước để xem lệnh gốc hoặc lỗi.

Dòng cuối mỗi lượt cho biết thời gian làm. Khi Emotion bị gián đoạn, **Continue** bắt đầu một lượt mới có tính phí sau khi bạn duyệt. **Show** đưa tới chỗ vừa sửa, **Undo** hoàn tác lượt mới nhất. **Retry** gửi lại yêu cầu khi lượt gần nhất bị dừng hoặc lỗi, vẫn qua bước duyệt như tin thường. Nếu lượt đó có thể đã tạo âm thanh trả phí, Studio hỏi lại trước. Bấm mốc thời gian như 0:05 trong câu trả lời để tới đúng chỗ trên timeline. Rê chuột vào tin của bạn để copy hoặc sửa và gửi lại. Tin sửa được gửi như tin mới, cuộc trò chuyện cũ vẫn giữ nguyên. Gõ `/copy` hoặc chọn **Copy this conversation** trong danh sách cuộc trò chuyện để copy toàn bộ.

Gõ **#** để xem mười khả năng, sắp xếp theo ngữ cảnh dự án. Nhóm Audio gồm Voiceover, Music, Sound effects và Clean audio. Nhóm Video gồm Captions, Remove background, Multicam và Storyboard. Nhóm Publish gồm Cover và Post. Tìm bằng tiếng Việt có hoặc không dấu, ví dụ `#phu de`. Bạn có thể chọn nhiều thẻ cho một tin nhắn. Chọn lại thẻ để bỏ hoặc nhấn dấu ×. Nếu muốn dùng một dịch vụ cụ thể, ghi rõ trong tin nhắn, ví dụ “Dùng Gemini đọc đoạn này”. Bấm **Export video** trên thanh công cụ khi cần xuất.

Gõ **/tools** rồi nhấn Enter để tự chạy công cụ local, kể cả khi chưa cài agent. Chọn **Plan an edit** tại đây nếu muốn nhờ model local đề xuất các bước.

1. Nhấn **+** để mở bảng chọn ngay phía trên ô nhập. Nhấn lại, nhấp ra ngoài hoặc dùng Esc để đóng. Gõ **@** cùng một phần tên để tìm trên mọi nhóm, ví dụ **@doi** tìm được “Đồi thông”. Dùng Tab hoặc Shift + Tab để chuyển nhóm, ↑ ↓ để duyệt, Enter để chọn, Shift + Enter để xuống dòng. Thẻ thời gian giữ ID và mốc cũ. Khi thấy **Changed** hoặc **Missing**, mở lại thẻ và cập nhật hoặc chọn lại.
2. Đặt vạch phát trong clip. Gõ `/tools split` để thêm **Split clip**, rồi dùng `/tools lower` để thêm **Lower music**. Bước thứ hai mặc định đặt âm lượng các clip trên track Music duy nhất về 35%. Nếu track có tên khác, chọn track và dùng **Gain**. Các thẻ công cụ nằm phía trên ô nhập, hàng chọn agent và model vẫn ở dưới. Bấm vào thẻ công cụ để đổi tham số, ghim đích, nhân bản hoặc chọn phạm vi. Dùng mũi tên trên thẻ để xếp thứ tự.
3. Chọn **Review**. **Back** trả về nháp, **Later** giữ yêu cầu để duyệt sau. **Apply** áp dụng các bước chỉnh sửa cùng lúc. Một lần ⌘Z hoàn tác cả lượt. Nếu tài liệu thay đổi sau khi duyệt, mở Review lại. Kết quả xuất ra đĩa và chi phí ngoài không thuộc lịch sử hoàn tác.
4. Thử `/review` để kiểm tra dự án rồi render ảnh. `/voice-mix` hạ nhạc và thêm fade. `/captions` cho dán SRT/VTT hoặc chọn tệp UTF-8 từ menu thẻ. `/storyboard` dùng mỗi dòng làm một lớp chữ theo thứ tự thời gian. `/footage` so hai frame, `/podcast` đồng bộ hai bản thu trên hai track theo âm thanh.
5. Công việc nặng có bước **Run** và cho xem kết quả trước khi giữ hoặc nhập vào Media. Chọn **To chat** để soạn yêu cầu khác. Dùng **Stop** hoặc `/stop` để dừng. Tác vụ chưa xong khi thoát sẽ chờ duyệt lại. File xem thử nằm trong bộ nhớ tạm, hãy nhập kết quả cần giữ trước khi chuyển dự án.

### Video templates

Lưu một video đã dựng thành mẫu, rồi làm video mới bằng cách thay cảnh quay và chữ. Nhịp cắt, logo, nhạc, màu và chuyển động giữ nguyên.

1. Mở video, nhấn ⌘K và chọn **Save as video template**, hoặc nhờ agent trong Chat. App chia video thành các phần và gợi ý phần nào giữ, phần nào thay, phần nào phải làm lại cho từng video. Bạn sửa gợi ý, đặt tên cho từng chỗ cần thay, xem kết quả thử với cảnh cũ rồi mới lưu. Agent chỉ đề xuất được, không tự lưu, kể cả khi bật Always allow.
2. Ở **Home**, chọn **New from template**, rồi **New video**. Thả cảnh quay, điền chữ và nhấn **Create project**. **Ask agent** tạo project với các file đã chọn và soạn sẵn tin nhắn để agent chọn đoạn đẹp trong cảnh quay.
3. Thả nhiều file vào form để làm nhiều video một lượt, mỗi file một project. Sau đó **Export all** xuất lần lượt vào thư mục bạn chọn.

Mẫu không chứa cảnh quay cũ, chỉ giữ một ảnh minh họa cho mỗi chỗ cần thay. Sửa hoặc xóa mẫu không ảnh hưởng các project đã tạo. Để chỉ đổi file của một clip mà giữ vị trí và thời lượng, mở menu của clip và chọn **Replace media…**. Chi tiết nằm trong [spec](docs/specs/video-templates.md).

### Skill cho agent

Mỗi project có [AGENTS.md](crates/library/project-template/AGENTS.md) và các skill tích hợp. [fframes-video](crates/library/project-template/.agents/skills/fframes-video/SKILL.md) dùng để dựng video, kèm năm tài liệu về thiết kế, âm thanh, phụ đề, API và 3D. [social-post](crates/library/project-template/.agents/skills/social-post/SKILL.md) dùng để làm cover và viết title, description đăng mạng xã hội. [video-template](crates/library/project-template/.agents/skills/video-template/SKILL.md) dùng để lưu video đã dựng thành mẫu và làm video mới từ mẫu.

Trong Chat, bạn có thể nhắn “Emotion Studio, làm intro 5 giây” hoặc “Làm intro 5 giây”. Mỗi lượt chat đều kèm hướng dẫn dùng `fframes-video` mặc định khi dựng, chỉnh sửa, kiểm tra và xuất video. Bạn không cần gọi tên skill hay gắn thẻ `#`. Nếu bạn chỉ hỏi về app, agent sẽ trả lời và giữ nguyên project.

App dùng `fframes` và `fframes_skia_renderer` cùng phiên bản `1.5.1-rc.2` (bản thử nghiệm). Agent áp dụng hướng dẫn sáng tạo qua công cụ Studio và các trường được hỗ trợ trong `project.json`. Các lệnh cài đặt và tạo project Rust trong skill gốc dành cho dự án fframes độc lập.

Mỗi project app tạo ra cũng là một crate Rust dùng fframes. Cảnh viết bằng Rust nằm trong `src/scenes` và hiện trên timeline như một clip: chọn mẫu trong Catalog, nhờ agent viết, hoặc sửa tệp bằng trình soạn thảo khác. App tự biên dịch lại, giữ hình của bản chạy được gần nhất khi code có lỗi, và hoàn tác cả code lẫn timeline trong một bước. Ngoài app, mở thư mục project và chạy `cargo run --release -- render film.mp4`. Trên macOS, bản đóng gói tự tải và cài engine ở lần mở đầu tiên (khoảng 250 MB, chiếm khoảng 1 GB trên ổ đĩa). Tiến độ nằm trên thanh tiêu đề, app vẫn dùng được trong lúc chờ và tự thử lại khi mất mạng. Bản Windows và Linux chưa có engine nên ẩn các mẫu cảnh. Chi tiết nằm trong [spec](docs/specs/fframes-projects.md).

App đóng gói sẵn nội dung và tạo một bộ dùng chung cho mỗi phiên bản trong thư mục `.emotion-studio` của thư viện. [Codex](https://developers.openai.com/codex/skills/) và [Antigravity](https://antigravity.google/docs/skills/) dùng `.agents/skills`. Khi chọn [Claude](https://code.claude.com/docs/en/skills), app bổ sung `CLAUDE.md` và `.claude/skills`. Trên macOS các file này là liên kết tương đối. App giữ lại file riêng của bạn và cập nhật liên kết do app quản lý khi mở project cũ. Nếu chuyển riêng một project sang thư viện khác, mở lại bằng Emotion Studio để khôi phục các liên kết.

Agent có thể đọc skill bằng `studio skill fframes-video`, `studio skill social-post`, `studio skill video-template` và tra cứu âm thanh bằng `studio skill fframes-video audio` ngay cả khi không truy cập được liên kết. Việc đọc skill không cần mạng. Gửi tin cho agent vẫn dùng CLI và tài khoản bạn đã chọn.

### Thêm ngữ cảnh với dấu +

- **Media** hiển thị tệp dự án. Chọn **Upload files** để nhập và ghim hoặc **Browse Library** để dùng lại tư liệu đã lưu trên máy.
- **Scenes** tập hợp nhóm clip, lớp chữ và ảnh trong dự án. **Brand kits** mở một phiên bản đã lưu trong chế độ xem xét riêng. **Inspirations** hiển thị mẫu Catalog trên máy. **Projects** ghim thông tin của dự án khác ở chế độ chỉ đọc.
- **Captions** có ba kiểu cho SRT/VTT. Chọn kiểu để thêm hoặc cập nhật bước Import captions. Dán phụ đề vào ô nhập hoặc bấm thẻ công cụ để chọn tệp. **Voices** liệt kê giọng có sẵn trên macOS. Chọn giọng để tạo bước Voiceover, nhập lời và duyệt trước khi chạy. ElevenLabs cần bật riêng trong Settings.
- **Timeline** ghim clip, track, nhóm, vùng I/O hoặc phần đang chọn. **Preview** cho phép ghim frame, chuyển sang Comment hoặc Draw, lấy ảnh hoặc so sánh frame. **Notes** mở lại các ghi chú và bản vẽ của cuộc hội thoại để ghim vào tin nhắn.
- **Tools** dùng để tự cấu hình các bước thủ công. Dấu **/** vẫn mở lệnh và workflow.

### Hội thoại và workflow

- `/clear` mở hội thoại trống. `/fork` tạo nhánh riêng từ hội thoại hiện tại. **Các nhánh cùng chỉnh một Timeline**. `/compact` rút gọn lịch sử, **Show originals** xem lại tin gốc. Dùng `/help` hoặc `/settings` để mở trợ giúp hoặc cấu hình.
- Thêm các bước vào bản nháp, nhập tên trên dòng đầu và chọn `/save`. Workflow giữ thứ tự và tham số. Khi nạp, chọn lại file, clip và thời gian cho lượt mới. Mở `/workflows` để xem các bước, bật tắt theo dự án, nạp hoặc xuất JSON. `/import` nhập ở trạng thái tắt. Ví dụ một tệp workflow hợp lệ là `{"version":1,"name":"Mix","steps":[{"id":"music","value":35},{"id":"fade","value":12}]}`. Chỉ các ID trong danh mục mới được chấp nhận.

### Công cụ tùy chọn

- Trên macOS, **Voiceover** dùng giọng hệ thống qua `say`. Xử lý tiếng và đồng bộ cần `ffmpeg`. Các worker dùng tệp tạm và chạy trong sandbox chặn mạng. App ưu tiên runtime riêng, sau đó tìm chương trình trong `/opt/homebrew/bin`, `/usr/local/bin`, `/usr/bin`.
- Khi mở lần đầu, Studio tải nền [Whisper Base đa ngôn ngữ](https://huggingface.co/ggerganov/whisper.cpp), [Qwen2.5 0.5B Instruct Q4_K_M](https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct-GGUF) và [U²-NetP](https://github.com/danielgatis/rembg/releases/tag/v0.0.0) vào thư mục `models` cạnh `prefs.json` (khoảng 644 MB nếu tải cả ba). Lần mở sau, Studio kiểm tra SHA-256 và chỉ tải lại tệp thiếu hoặc hỏng. Chế độ headless và benchmark không tải model.
- Trong **Settings → Local models**, xem tiến độ từng model, nhấn **Cancel** để hủy tải, **Retry** khi lỗi hoặc **Download again** để tải lại. Studio chỉ thay tệp cũ sau khi kiểm tra xong tệp mới. **Choose file…** dùng model riêng. **Forget** ngừng sử dụng và tự tải model đó, vẫn giữ tệp. Nhấn **Download** để bật lại model mặc định.
- Lần mở đầu trên macOS, Studio cũng tải và cài hai runtime riêng vào thư mục `models`. **Media runtime** gồm Python 3.12, pywhispercpp, FFmpeg, NumPy, Pillow và ONNX Runtime cho tạo phụ đề, xử lý âm thanh và xóa nền. **Language runtime** dùng llama.cpp cho model GGUF. Các gói được ghim phiên bản và SHA-256, không cần quyền quản trị hay Python hệ thống. Studio kiểm tra trong sandbox chặn mạng trước khi thay bản cũ. Trong **Settings → Local models**, chọn **Retry** nếu cài lỗi hoặc **Reinstall** để cài lại. Headless và benchmark không tự cài.
- Trong Chat, chọn **Plan an edit** và nhập yêu cầu như “Tắt tiếng clip”. Qwen chỉ nhận văn bản, có thể đề xuất tối đa 12 bước từ 11 công cụ (chia clip, cắt đầu/cuối, nhân đôi, âm lượng, tắt tiếng, hạ nhạc, fade in/out, kiểm tra dự án, xem thông tin clip). Duyệt danh sách và chỉnh đích, vị trí hoặc thông số trước khi áp dụng. Model không phân tích nội dung video hoặc tự sửa timeline.
- **Storage → Temporary files** cho chọn thư mục cục bộ dùng khi chạy công cụ, mặc định là cache của dự án.

### Voice & Audio

Mở **Settings → Voice & Audio → Accounts**. Kết nối ElevenLabs hoặc Google Gemini bằng API key. Gemini dùng để tạo lời đọc và hội thoại hai giọng. Khóa ElevenLabs đã lưu tiếp tục dùng được. Chọn tài khoản trong **Access and limits** để bật từng tác vụ và đặt trần số lượt gửi của tài khoản hoặc mỗi project. Số 0 nghĩa là không giới hạn. Các trần áp dụng cho yêu cầu âm thanh qua hàng đợi của Studio. Preview và công cụ ElevenLabs thủ công qua **/tools** vẫn có bước duyệt riêng.

- **Accounts → Agent defaults** đặt tài khoản và model mặc định theo tác vụ cho app hoặc project. Studio ưu tiên lựa chọn chỉ định trong yêu cầu, sau đó đến mặc định phù hợp của project, của app và cuối cùng là tài khoản tương thích còn lại. **Pin voice** gắn giọng với tên nhân vật để dùng trong Chat.
- **Usage** thống kê số yêu cầu đã gửi, đang chờ, kết quả dùng lại và thời lượng tạo theo tài khoản, kèm số liệu do dịch vụ trả về. Lọc theo dự án hiện tại hoặc tất cả dự án, 7 ngày, 30 ngày hoặc toàn bộ thời gian. Các lượt cũ thiếu ngày chỉ xuất hiện trong **All time**. Hạn mức luôn tính trên toàn bộ thời gian.
- Nhắn “Dùng Gemini đọc lời mở đầu và ElevenLabs tạo tiếng chuông cửa 2 giây ở giây thứ 5”. Agent gọi `studio ai generate` để tạo lời đọc, hội thoại, hiệu ứng hoặc nhạc. Tài khoản có thể bị tính phí ngay trong giới hạn lượt đã đặt. Khi cả nhóm hoàn tất và agent kết thúc lượt chat, Studio tự nhập kết quả và đặt clip lên timeline. Có thể hoàn tác việc chèn clip bằng ⌘Z. Chi phí đã phát sinh vẫn giữ nguyên.
- Bản nháp hoặc yêu cầu tải tệp lên để chép lời và căn lời được duyệt trực tiếp trong Chat. Xem lại lịch sử dùng dịch vụ ở **Usage**. Thống kê dựa trên nhật ký cục bộ, không bao gồm nghe thử giọng, công cụ ElevenLabs thủ công và hoạt động ngoài app.
- Nhật ký AI, lời thoại, kết quả và số liệu sử dụng được lưu cục bộ trong `ai/` cạnh thư mục `credentials/`. Nhật ký không mã hóa. Khóa của tài khoản mới được mã hóa trong `accounts/` với hai tệp riêng cho từng kết nối. Không chia sẻ các thư mục này. Tham khảo [giao diện dành cho agent](docs/ai-providers.md).

### ElevenLabs

1. Mở **Settings → Voice & Audio**, dán API key rồi bấm **Connect**. Để tải danh sách, cấp quyền đọc Models và Voices. Tạo giọng cần quyền Text to Speech. Studio kiểm tra khóa và tải danh sách trực tiếp từ ElevenLabs trước khi lưu. Nếu đã có khóa trong Keychain trên Mac, chọn **Move from Keychain… → Move key** thay cho thao tác dán khóa. macOS có thể yêu cầu cấp quyền trong bước này. Studio chỉ xóa bản trong Keychain sau khi đọc lại và xác minh bản đã mã hóa. Nếu macOS từ chối xóa, Studio sẽ báo bản cũ vẫn còn. Dán khóa trực tiếp không thay đổi Keychain.
2. Mở **Select models…** để chọn nhiều model cho Chat. Bấm **Use** hoặc chọn **Active model** để đặt model cho lần tạo tiếp theo. Studio nhớ lựa chọn khi mở lại. **Voice** cho phép chọn giọng theo tên. Bấm **Refresh** để lấy lại danh sách giọng, hoặc **Enter voice ID** nếu khóa thiếu quyền đọc giọng.
3. Sửa câu mẫu trong **Voice preview** (tối đa 240 ký tự). **Generate & play…** hiển thị nội dung, model và giọng để duyệt. Xác nhận gửi một yêu cầu có thể tính phí. **Stop** dừng phát và **Replay** phát lại bản tạm trên máy. Rời mục này sẽ xóa bản tạm.
4. Chọn **# ElevenLabs voice** trong Chat. Dùng **Switch model…** nếu đã chọn nhiều model. Kiểm tra giọng cùng nội dung rồi nhấn **Allow once** cho từng lần gửi. Khi bị timeout sau khi gửi, kiểm tra lịch sử ở nhà cung cấp trước khi thử lại để tránh trả phí hai lần.

Studio mã hóa API key bằng AES-256-GCM và tự mở khóa khi cần. Trên macOS, thư mục `~/Library/Application Support/com.etech.emotionstudio/credentials/` chứa bản mã `elevenlabs.enc` và khóa ngẫu nhiên `elevenlabs.key`. Hai tệp này nằm ngoài dự án và chỉ cấp quyền đọc, ghi cho tài khoản hiện tại. Ai đọc được cả hai tệp đều có thể giải mã API key, kể cả từ bản sao lưu. Tránh chia sẻ thư mục này.

**Manage key…** cho phép thay hoặc gỡ khóa. **Remove key…** xóa cả hai tệp và giữ lại thiết lập giọng. Nếu mất tệp khóa mã hóa, hãy gỡ bản bị lỗi rồi kết nối lại. Khóa mới chỉ thay khóa cũ sau khi tải thành công danh sách model đọc văn bản. Có thể tắt ElevenLabs mà vẫn giữ khóa. **Voiceover** của macOS vẫn chạy cục bộ.


## Cài đặt

Cần [Rust qua rustup](https://rustup.rs) và [Homebrew](https://brew.sh). Mọi lệnh đều chạy qua cargo:

```sh
cargo xtask setup       # thư viện cho fframes, CLI `rune` đúng revision đang pin, công cụ dev
cargo xtask setup-hot   # tuỳ chọn: Dioxus CLI 0.7.10 để `cargo xtask dev` vá code nóng
cargo xtask engine      # engine và rustc để app biên dịch cảnh Rust, khoảng 1 GB trong target/engine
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

## Thử thanh toán Polar trên macOS

Đặt repo `emotion-studio-service` cạnh repo desktop hoặc đặt `EMOTION_STUDIO_SERVICE_DIR` trỏ đến repo đó. Cài phụ thuộc bằng `pnpm install --frozen-lockfile` trong repo service. Cần phiên Polar CLI đăng nhập Sandbox và token Sandbox của Worker theo hướng dẫn trong `docs/architecture.md` của service.

Trong repo desktop, chạy một trong hai lệnh sau.

```sh
cargo xtask dev-sandbox         # Mở app, API, CMS, trang đăng nhập và listener webhook
cargo xtask dev-sandbox --check # Kiểm tra với D1 tạm, rồi thoát mà không mở app hoặc đặt đơn
```

1. Mở **Plans & credits** trong cửa sổ có nhãn **Polar Sandbox**. Đăng nhập bằng email thử bạn quản lý, nhập mã local `000000` rồi bấm **Approve** trên trình duyệt. Dùng email có tên miền thật để Polar chấp nhận.
2. Chọn **Upgrade to Pro**. Chỉ dùng thẻ thử trên Polar Sandbox. Quay lại app và bấm **Refresh** khi cần. Khi Pro đã hoạt động, dùng **Buy credits** để thử nạp thêm.
3. Đối chiếu đơn và số dư ở [CMS local](http://localhost:5473/apps/emotion-studio/billing). Thoát app hoặc nhấn `Ctrl+C` để dừng các dịch vụ. Phiên đăng nhập và D1 được giữ riêng tại `~/Library/Application Support/Emotion Studio Polar Sandbox/` cho lần chạy tiếp theo.

Chế độ này chạy bản debug trực tiếp, không có hot reload. Dùng `cargo xtask dev` để phát triển như thường lệ. Nếu cấu hình Sandbox thiếu hoặc cổng đang bận, lệnh sẽ dừng.

## Giới hạn cache Rust trên máy

Khi phát triển, dùng `cargo xtask build -p emotion-studio`, `cargo xtask test` hoặc `cargo xtask check` để kiểm tra dung lượng trước và sau tác vụ. `cargo xtask dev` kiểm tra khi mở và thoát bình thường, không dọn giữa các lần vá nóng. `cargo xtask verify`, `cargo xtask lint`, `cargo xtask ci`, `cargo lint`, `cargo snap` và các tác vụ Bacon cũng dùng cơ chế này. Lệnh Cargo gốc như `cargo build` hoặc `cargo test` chỉ dùng cấu hình biên dịch tiết kiệm dung lượng. Chạy `cargo xtask cache optimize` sau các lệnh đó nếu cần.

| Lệnh | Tác dụng |
| --- | --- |
| `cargo xtask cache status` | Xem dung lượng `target/debug`, chỗ trống trên ổ đĩa và ngưỡng hiện tại. |
| `cargo xtask cache optimize` | Dọn khi vượt giới hạn hoặc thiếu chỗ trống. Giữ file thực thi ở ngay dưới `target/debug`. |
| `cargo xtask cache clean` | Xóa toàn bộ nội dung `target/debug` trừ file khóa Cargo, kể cả file thực thi. Lần build kế tiếp sẽ lâu hơn. |

Mặc định cảnh báo từ **8 GiB**, dọn khi vượt **10 GiB** hoặc khi ổ đĩa còn dưới **15 GiB** trước khi build. Đây là giới hạn mềm cho riêng `target/debug`. Dung lượng có thể tăng tạm thời trong lúc chạy. Trình dọn thử xóa `incremental` trước rồi đo lại. Nếu vẫn vượt ngưỡng, nó xóa `deps`, `build`, `.fingerprint` và `examples`. Nếu vẫn thiếu chỗ, nó cảnh báo và dừng dọn. Khi có tác vụ khác đang build hoặc test, việc dọn được hoãn đến lần kiểm tra tiếp theo. Lệnh tạo file để chạy sau như `test --no-run` và `build --example` bỏ qua lượt dọn cuối.

Các profile `dev` và `test` tắt biên dịch tăng dần và giữ thông tin file, dòng cho backtrace. Debugger sẽ có ít thông tin về biến hơn. Rune Hot Reload vẫn bật biên dịch tăng dần. Cache Rune, `target/tools` của xtask, bản release, thư viện dự án và model AI nằm ngoài phạm vi dọn.

Đặt biến môi trường trong shell để tùy chỉnh trên từng máy. Ví dụ sau nâng giới hạn lên 16 GiB và cảnh báo từ 12 GiB cho một lần chạy.

```sh
EMOTION_CACHE_LIMIT_GIB=16 EMOTION_CACHE_WARN_GIB=12 cargo xtask verify
```

Các ngưỡng nhận số nguyên GiB. Nếu chỉ đổi giới hạn thì cảnh báo ở 80% giới hạn. Dùng `EMOTION_CACHE_MIN_FREE_GIB` để đổi mức trống tối thiểu hoặc `EMOTION_CACHE_AUTO=0` để tắt tự dọn. CI, `verify --plan` và thư mục build tùy chỉnh không tự dọn.

## Bản build từ CI

Push nhánh và PR chỉ chạy kiểm tra Linux. Để chạy kiểm thử đầy đủ trên macOS, vào **Actions → Verify → Run workflow**.

Để thử đóng gói, chọn **Actions → Release → Run workflow** trên một nhánh. Đẩy tag `vX.Y.Z` từ commit đã vào `main` để tự động phát hành cho ba hệ điều hành lên GitHub và CMS. Xem [hướng dẫn phát hành và chạy lại](docs/cross-platform.md).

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
| `crates/scenes` | Biên dịch cảnh Rust của dự án và chạy chúng trong tiến trình riêng. |
| `crates/engine` | Thư viện mà cảnh Rust dùng, và chương trình của mỗi dự án. |
| `crates/library` | Dự án trên đĩa: mỗi dự án một thư mục, kèm file media đã nhập. |
| `crates/agent` | Chạy CLI của Claude, Codex, Antigravity và đọc những gì chúng làm. |
| `crates/app` | Cửa sổ Rune: chat, xem trước, media, timeline, xuất file. |
| `xtask` | Các lệnh phát triển nhiều bước: `cargo xtask`. |

Chi tiết kiến trúc và các giới hạn của fframes, Rune nằm trong [CLAUDE.md](CLAUDE.md).

## Giấy phép bên thứ ba

Font Inter đi kèm dùng giấy phép [SIL Open Font License](crates/render/assets/Inter-OFL.txt). Icon là [Phosphor Icons](https://phosphoricons.com), giấy phép [MIT](crates/app/assets/phosphor/LICENSE).

Skill [fframes-video](https://github.com/dmtrKovalenko/fframes/tree/71b9259bdeb19c673afcd8266881d732e29ff6d9/skills/fframes-video) và năm tài liệu tham chiếu được lấy nguyên bản từ commit `71b9259` của Dmitriy Kovalenko, theo [giấy phép MIT](crates/library/project-template/.agents/skills/fframes-video/LICENSE.txt).

## Kiểm tra thay đổi trước khi nghiệm thu

Chạy `cargo xtask verify --plan` để xem phạm vi, sau đó `cargo xtask verify` để kiểm tra.
Xem [quy trình phát triển, các chế độ kiểm thử và đo chất lượng](docs/verification.md)
và [quy tắc sản phẩm](docs/product/rules.md).
