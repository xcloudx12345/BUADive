# Bàn giao phân tích độ tin cậy, độ trễ và RAM của BUADive

Ngày bàn giao là 01/01/2027. Tài liệu tổng hợp mã nguồn, trace người dùng cung cấp và các mẫu đo bộ nhớ trong phiên làm việc trước. Các mẫu đo chưa được đo lại lúc xuất bản tài liệu.

## 1. Phạm vi và mốc mã nguồn

- Repo là `xcloudx12345/BUADive`, nhánh `fix/provider-plan-decoding`, thuộc PR #3 đang mở vào `main`.
- Mốc mã nguồn được phân tích là `0ed8cab4f3d222a14c270173331343774399d524`.
- Commit bàn giao chỉ chứa tài liệu. Các bản sửa mã đang dở tại máy cũ chưa được commit hoặc push. Clone nhánh ở nơi khác sẽ không có các bản nháp đó.
- Người dùng muốn đánh giá cơ chế và điểm yếu xử lý nhanh trước khi tiếp tục triển khai. Thứ tự dưới đây là đề xuất, chưa phải lựa chọn triển khai đã được xác nhận.

### Ràng buộc đã thống nhất

- Trao đổi bằng tiếng Việt, dựa trên bằng chứng và ghi rõ điều chưa kiểm chứng.
- Giải quyết theo các lớp dùng chung, tránh vá riêng từng lỗi YouTube hoặc từng model.
- Không cài Rust hoặc build tại máy người dùng. Dùng GitHub Actions cho test và installer. Gom thay đổi trước khi push và theo dõi workflow đã khởi chạy đến khi kết thúc.
- Không merge PR #3 vào `main` khi chưa được yêu cầu.
- Không đổi model, thiết lập giọng nói hoặc thiết lập ứng dụng. Không tắt ứng dụng đang chạy để thử giảm RAM.
- `rustyfiles` được chấp nhận là trình quản lý tệp mặc định. Không cần ép mở Windows Explorer.

## 2. Cơ chế hiện tại đã tốt đến đâu

Nền tảng kiểm soát thực thi có những phần đáng giữ lại. Tuy nhiên, hợp đồng giữa provider, quan sát UI, thực thi và xác minh còn thiếu nhất quán. Sửa parser riêng cho DeepSeek chưa xử lý được hover, hiểu sai trạng thái hoàn thành hoặc vòng đời model cục bộ.

### Những phần đang hữu ích

- Execution gate kiểm soát thế hệ tác vụ, hành động trùng, cửa sổ đích và quyền cho hành động quan trọng.
- Có kiểm tra hủy và xác nhận lại control hiện tại trước một số thao tác.
- `plan_guard.rs` có postcondition tùy chọn và rào chắn popup.
- Observer ngừng polling Live Eyes khi không hoạt động.
- Trace và ảnh telemetry có giới hạn. Bản rà soát có giới hạn 50 trace và 600 event mỗi run.
- Gemini Live dùng tool `buadive_plan`. Future transport đã boxed để tránh tràn stack trên Windows.

### Những điểm yếu dùng chung

| Lớp | Vấn đề | Hướng xử lý |
| --- | --- | --- |
| Provider | OpenAI-compatible planner yêu cầu JSON bằng prompt, chưa khai báo native tools tại mốc phân tích | Dùng native tool calling và xác thực toàn bộ lời gọi trước dispatch |
| Chẩn đoán | Lỗi không nhận diện có thể bị quy thành `InvalidModel` | Giữ nguyên nhân gốc đã lọc bí mật và phân loại đúng lớp lỗi |
| Hoàn thành | Một số nhánh coi thay đổi hình ảnh là `Verified` | Xác minh điều kiện hoàn thành cụ thể của yêu cầu |
| Hover | Control biến mất khi con trỏ rời vùng hoặc trạng thái hết hiệu lực giữa hai lượt | Gộp reveal, tra lại control, thao tác và quan sát trong một thao tác hữu hạn |
| Lệnh tiếng Việt | Local reflex bỏ qua một số lệnh, khớp nhãn playback chủ yếu bằng tiếng Anh | Chuẩn hóa dùng chung, phân biệt đặt trạng thái với toggle |
| Tài nguyên | Dừng polling vẫn giữ process model thị giác | Quản lý vòng đời model theo hoạt động và thời gian nhàn rỗi |
| Tự học | `SUCCESS` chưa luôn có bằng chứng ngữ nghĩa đủ mạnh | Hoàn thiện postcondition trước khi tự lưu và dùng lại quy trình |

## 3. Native tool calling và DeepSeek

### Bằng chứng tại mốc phân tích

- `crates/buadive-providers/src/byok.rs` gửi hội thoại và yêu cầu JSON bằng prompt cho tuyến OpenAI-compatible. Tuyến này chưa khai báo native API tools.
- `crates/buadive-providers/src/dsml.rs` nhận delimiter `<｜DSML｜`. Trace mới dùng `<｜｜DSML｜｜`, khiến một số response không được giải mã.
- Model thỉnh thoảng trả JSON đúng chưa chứng minh ứng dụng đang dùng native tool calling.

### Hướng xử lý đề xuất

1. Adapter OpenAI-compatible chung khai báo một tool có kiểu rõ ràng, ví dụ `buadive_plan`. Nếu endpoint hỗ trợ, yêu cầu tool cụ thể và tắt lời gọi song song.
2. Gom đủ arguments của JSON hoặc SSE. Kiểm tra schema và toàn bộ batch trước khi chuyển sang executor. Không thực thi plan còn thiếu.
3. Chỉ chuyển sang JSON tương thích khi endpoint/model được xác nhận không hỗ trợ tools hoặc có cấu hình rõ ràng. Cache kết quả theo endpoint/model với giới hạn kích thước.
4. Phân biệt endpoint từ chối tham số tools, response text-only, arguments hỏng, stream bị cắt và lỗi mạng. Không chuyển mọi lỗi sang JSON vì có thể che mất lỗi giao thức.
5. Giữ parser tương thích như một tuyến có chủ đích và có test. Tránh dùng trích JSON/DSML từ văn bản làm hợp đồng mặc định cho mọi response.

Native tool calling cần request đúng từ ứng dụng và hỗ trợ thực tế của endpoint/model. Chỉ nhắc model trong prompt chưa bảo đảm được giao thức. Giao thức đúng vẫn cần xác minh chất lượng plan và kết quả thao tác.

### Gemini Live còn cần chẩn đoán

- `crates/buadive-core/src/network.rs` có nhánh mặc định phân loại lỗi thành `InvalidModel`. Harness có thể ghi thông báo chẩn đoán thay cho nguyên nhân Live gốc.
- `gemini_live.rs` mở WebSocket theo từng lượt lập kế hoạch. Tại mốc phân tích, `turnComplete=true` mà chưa có plan sẽ lỗi ngay. Chưa kiểm tra `interactionStatus`.
- Tham chiếu OpenSky từng đối chiếu có kiểm tra `interactionStatus != IN_PROGRESS`. Đây là giả thuyết giao thức cần test, chưa xác nhận là nguyên nhân Live lỗi trên máy người dùng.
- Giữ future đã boxed. Lời nói hoặc transcription không được tự chuyển thành hành động thực thi.

## 4. Hover, trạng thái hoàn thành và độ trễ

### Giữ hover xuyên suốt thao tác

Người dùng đã làm rõ control chỉ hiện khi con trỏ nằm trong một vùng nhất định. Đọc UIA hoặc chụp ảnh ở một lượt rồi chờ cloud quyết định tiếp có thể làm trạng thái hết hiệu lực. UIA InvokePattern cũng không chứng minh chuột đã được đưa vào vùng hover.

Thao tác đề xuất phải xác nhận cửa sổ và vùng đích, đưa chuột vào vùng, chờ control hiện, tra lại control mới, thực thi và quan sát khi con trỏ còn ở đó. Thao tác phải kết thúc khi thành công, hết hạn, bị hủy hoặc người dùng di chuột.

Không giữ quyền điều khiển con trỏ trong lúc chờ cloud lập kế hoạch. Không coi tọa độ hoặc element ID cũ là bền vững. Có thể dùng `RangeValuePattern` nếu slider hỗ trợ. Chưa xác minh slider YouTube trên máy này có expose pattern đó.

### Hoàn thành ngay khi trạng thái đã đúng

Trong trace `10973479-8c77-4736-96b4-de741faa1d49`, yêu cầu là `NGỪNG VIDEO`. Sau Space, nút đổi thành `Phát (k)`, phù hợp với video đã dừng. Lượt sau lại bấm Phát và làm video chạy tiếp.

Cần kết quả điều khiển riêng khi mục tiêu đã thỏa mãn. Không toggle sau khi đã quan sát trạng thái đúng. Nếu không rõ trạng thái hoặc toggle có thể đã được gửi, quan sát lại trước khi retry. Chuẩn hóa tiếng Việt phải dùng chung cho phân loại, local reflex và kiểm tra hoàn thành.

### Đọc đúng số liệu trace

- Trace `62cedc34-1d41-4236-b745-62747791e34d` có header `173229 ms` và `47 calls`, nhưng gộp nhiều yêu cầu trong hội thoại.
- Riêng yêu cầu âm lượng mất khoảng 88 giây, từ 04 giờ 29 phút 11 giây đến 04 giờ 30 phút 39 giây theo timestamp của trace.
- Có nhiều vòng quan sát lặp lại, thao tác mute không cần thiết và nhầm giữa phím dự định bấm với phím đã dispatch.
- Kết thúc có DOM `50%` và `50âm lượng`, là bằng chứng cụ thể hơn việc chỉ thấy màn hình thay đổi.

Nên giữ trace hội thoại, đồng thời có ID và metrics riêng cho từng yêu cầu. Tách thời gian provider, parse/retry, executor và quan sát. Chưa đủ số đo để hứa mức tăng tốc cố định.

## 5. RAM và vòng đời tài nguyên

### Mẫu đo đã ghi nhận trong phiên trước

| Process | PID lúc đo | Working set | Private memory |
| --- | --- | --- | --- |
| `buadive.exe` | 5712 | 2820 MiB | 1931 MiB |
| `llama-server.exe`, process con | 22312 | 1843 MiB | 2539 MiB |

PID có thể đã thay đổi. 2820 MiB xấp xỉ 2,75 GiB. Không cộng working set của hai process rồi coi đó là lượng RAM vật lý riêng biệt chính xác. Working set, private memory và kích thước file model là các đại lượng khác nhau.

Process con dùng Dive Vision `dive-vision-0.8b-v2.5-Q4_K_M.gguf`, projector `dive-vision-0.8b-v2.5.mmproj-Q8_0.gguf`, context 6144, parallel 1, threads 4 và GPU layers 99.

Cấu hình từng đọc cho thấy voice dùng Cohere Vietnamese Nano BF16, file khoảng 898 MiB, `always_listening=true`, `idle_unload_secs=300` và `wake_on_hey_dive=false`. Không thay đổi các thiết lập này.

### Điều đã xác định và giới hạn

- `observer.rs` dừng polling khi inactive, nhưng `OneJevClient` dùng chung vẫn giữ process con. Chưa tìm thấy idle unload cho process thị giác trong lần rà soát.
- Timer unload giọng nói chỉ chạy trong nhánh muted/idle. Always-listening vẫn giữ nhận dạng hoạt động.
- Trace và ảnh có giới hạn. Chưa có bằng chứng chúng giải thích được vài GiB bộ nhớ.
- Chưa chứng minh memory leak. Chưa phân bổ được 2,8 GiB working set của process chính cho model, cache, ảnh, UI hoặc thành phần khác.
- Chưa có số đo trước/sau để cam kết mức giảm RAM.

### Hướng kiểm tra và thiết kế

1. Đo từng process khi mới mở, sau load voice, sau load vision, sau tác vụ và sau nhàn rỗi. Ghi working set, private memory, trạng thái model và số request đang chạy.
2. Lặp nhiều tác vụ để phân biệt tải model lần đầu, cache ổn định và tăng trưởng không dừng. Dùng profiler để xác định allocation của process chính nếu cần.
3. Dùng bộ đếm hoạt động hoặc lease cho model. Request đang chạy giữ model. Timer chỉ unload khi không còn request sử dụng.
4. Test tranh chấp load, inference, hủy, unload và request mới. Đo cả độ trễ tải lại.
5. Giữ lựa chọn always-listening. Nếu tiết kiệm RAM thay đổi khả năng nghe, cần làm rõ lựa chọn đó trước.

## 6. Tự rút kinh nghiệm và lưu skill

Hướng phù hợp là bộ nhớ quy trình có cấu trúc, giới hạn dung lượng và gắn với bằng chứng hoàn thành. Mỗi mục có điều kiện áp dụng, thao tác được hỗ trợ, cách tra control hiện tại và postcondition.

- Scope theo ứng dụng, website và mục tiêu chuẩn hóa.
- Lưu vai trò, tên control và tham số an toàn. Tránh ID tạm, tọa độ cũ, nội dung nhập nhạy cảm và bí mật.
- `SUCCESS` hoặc `Verified` chỉ dựa trên thay đổi hình ảnh chưa đủ công nhận quy trình.
- Ban đầu chỉ gợi ý cho planner. Quy trình lưu lại không cấp thêm quyền thực thi.
- Theo dõi số lần dùng, thành công, thất bại và phiên bản. Vô hiệu hóa gợi ý liên tục thất bại.
- Xóa bộ nhớ phải xóa cả kho quy trình.

Bản nháp đang dùng bằng chứng âm lượng YouTube và khớp mục tiêu hẹp. Chưa thể gọi đây là tự học tổng quát đã hoàn thành. Nên hoàn thiện postcondition dùng chung trước khi mở rộng.

## 7. Các điểm yếu xử lý nhanh và thứ tự đề xuất

Mức công sức chỉ là tương đối. Chưa có ước lượng giờ đáng tin cậy và chưa chốt triển khai toàn bộ.

| Ưu tiên | Công việc | Công sức / rủi ro | Điều kiện nghiệm thu |
| --- | --- | --- | --- |
| 1 | Giữ lỗi provider gốc đã lọc bí mật | Nhỏ / thấp | Phân biệt transport, HTTP, giao thức và plan hỏng, không lộ key |
| 2 | Metrics theo từng yêu cầu | Nhỏ đến vừa / thấp | Nhiều yêu cầu không cộng nhầm duration/calls |
| 3 | Hoàn thành khi playback đã đúng trạng thái | Nhỏ đến vừa / vừa | Đã pause thì không phát lại, không toggle mù khi thiếu trạng thái |
| 4 | Chuẩn hóa lệnh tiếng Việt dùng chung | Nhỏ đến vừa / thấp | Cách diễn đạt và nhãn Anh/Việt cho kết quả nhất quán |
| 5 | Native tools và tuyến tương thích có kiểm soát | Vừa / vừa | Có fixture cho request, SSE, schema, unsupported tools và fallback |
| 6 | Hover trọn vòng | Vừa / vừa | Control hiện qua action và observation, nhường khi người dùng di chuột |
| 7 | Đo và quản lý vòng đời model | Vừa / vừa đến cao | Không unload lúc inference, nhả khi idle, có đo trước/sau |
| 8 | Bộ nhớ quy trình tổng quát | Lớn / cao khi xác minh yếu | Chỉ học từ postcondition hợp lệ, không sai scope hoặc vượt quyền |

Bốn mục đầu là ứng viên xử lý nhanh. Native tools, hover và vòng đời model cần test tích hợp riêng. Tự học đi sau bằng chứng hoàn thành đáng tin cậy.

### Bổ sung đánh giá khả năng sửa ngày 02/01/2027

Phần bổ sung trả lời câu hỏi những mục nào có thể sửa và nên kiểm chứng ra sao. Đánh giá dựa trên tài liệu bàn giao ở mốc `0ed8cab` và trao đổi tiếp theo. Trong lần xuất bản này chưa tái hiện trace, rà soát lại toàn bộ mã nguồn hoặc đo RAM. Các tiêu chí dưới đây là đề xuất cho đợt triển khai sau. Chưa có bản sửa hay kết quả kiểm thử mới đi kèm.

#### Nhóm đầu có phạm vi rõ ràng

**1. Chẩn đoán lỗi provider**

- Giữ nguyên nhân gốc sau khi lọc bí mật để người dùng và trace có thể phân biệt lỗi kết nối, HTTP/quota, model không hợp lệ, lỗi giao thức và plan không hợp lệ. Giữ lỗi chưa nhận diện được ở nhóm chưa xác định.
- Fixture đề xuất bao gồm timeout, ngắt kết nối, từ chối truy cập, hết quota, endpoint báo model không tồn tại và arguments hỏng. Thông báo mơ hồ cần giữ trạng thái chưa xác định cùng nguyên nhân gốc.
- Kiểm tra cả lỗi hiển thị, chuỗi nguyên nhân và trace để API key, Authorization header hoặc dữ liệu nhạy cảm trong request không bị ghi ra ngoài.

**2. Metrics theo từng yêu cầu**

- Gắn ID riêng từ lúc nhận yêu cầu đến kết quả cuối. Giữ liên kết với trace hội thoại và ghi số lần gọi provider, retry cùng thời gian provider, parse, executor và quan sát.
- Dùng fixture có ít nhất hai yêu cầu trong cùng hội thoại, một lượt retry và một lượt hủy. Đối chiếu từng yêu cầu với các event thực tế để tránh cộng dồn thời gian hoặc số lần gọi sang yêu cầu tiếp theo.
- Kiểm tra tổng thời gian bằng đồng hồ đơn điệu. Nếu các pha chạy chồng nhau, số liệu cần thể hiện phần chồng lấn và tránh cộng thời gian thành phần thành tổng độ trễ giả.

**3. Hoàn thành khi trạng thái đích đã đạt**

- Biểu diễn riêng yêu cầu đặt trạng thái như dừng hoặc phát và yêu cầu toggle. Khi đã quan sát trạng thái đích, kết thúc mà không gửi thêm phím hoặc click làm đảo trạng thái.
- Regression đề xuất gồm video đang dừng với nhãn `Phát (k)`, video đang phát với nhãn `Tạm dừng (k)`, nhãn Play/Pause tiếng Anh và control chưa rõ trạng thái. Kiểm chứng cách hiểu nhãn trên fixture trước khi thử Windows thật.
- Khi dispatch đã gửi nhưng kết quả chưa rõ, quan sát lại trước khi retry toggle. Test mất focus, control cũ, hủy tác vụ và bảo đảm yêu cầu dừng không làm video phát lại.

**4. Chuẩn hóa tiếng Việt dùng chung**

- Dùng chung cách chuẩn hóa cho phân loại ý định, local reflex và xác minh hoàn thành. Giữ câu gốc để phản hồi và chẩn đoán.
- Fixture đề xuất bao gồm chữ hoa/thường, Unicode dựng sẵn và tổ hợp, khoảng trắng thừa, biến thể có dấu/không dấu đã hỗ trợ và nhãn giao diện Anh/Việt. Thêm các cặp ý định đối nghịch cùng câu phủ định như `đừng phát video`.
- Kiểm tra số và đơn vị như `50%` vẫn được giữ đúng. Chuẩn hóa không được làm các lệnh khác nghĩa cùng kích hoạt một hành động.

#### Nhóm tiếp theo cần tích hợp trên Windows

**5. Native tool calling**

Phần adapter và parser có thể kiểm tra bằng fixture. Khả năng endpoint/model chấp nhận tools cần kiểm chứng riêng. Fallback phụ thuộc bằng chứng endpoint không hỗ trợ tools hoặc cấu hình tương thích rõ ràng. Lỗi mạng, quota, stream bị cắt hoặc arguments hỏng phải giữ đúng nguyên nhân.

Tiêu chí nghiệm thu đề xuất bao gồm request khai báo đúng tool, JSON/SSE được gom đủ, schema được xác thực trước dispatch và toàn bộ batch bị chặn nếu có lời gọi không hợp lệ. Kiểm tra cache khả năng hỗ trợ được tách theo endpoint/model và có giới hạn. Bổ sung trường hợp text-only, nhiều tool call và hủy giữa stream.

**6. Hover trọn vòng**

Fixture có thể kiểm tra thứ tự reveal, tra lại control, thao tác và quan sát. Trên Windows thật cần kiểm tra control chỉ hiện khi hover, control đổi sau reveal, cửa sổ mất focus và con trỏ do người dùng di chuyển. Vòng thao tác có thời hạn, tôn trọng hủy và nhường quyền khi người dùng can thiệp. Tránh giữ con trỏ trong thời gian chờ cloud. Chỉ dùng `RangeValuePattern` sau khi xác nhận control hiện tại hỗ trợ.

**7. Vòng đời model và RAM**

Đo trước khi quyết định chính sách unload. Bộ đếm hoạt động hoặc lease cần bao phủ request đang load và inference. Test tranh chấp request mới với timer unload, hủy inference, load thất bại và tải lại. Đối chiếu log trạng thái model với working set, private memory và độ trễ tải lại trên Windows. Giữ nguyên lựa chọn model và always-listening của người dùng trong quá trình đánh giá. Chưa có số liệu để cam kết mức giảm RAM hoặc tăng tốc.

#### Phụ thuộc và thứ tự triển khai đề xuất

- Bắt đầu bằng mục 1–4 để có chẩn đoán và metrics rõ ràng, đồng thời giảm lỗi hiểu ý định và đảo trạng thái. Đây là đề xuất ưu tiên. Người dùng chưa yêu cầu triển khai các mục này trong lần xuất bản tài liệu.
- Tiếp theo xử lý native tools và hover với regression riêng cho từng lớp. Dùng metrics theo yêu cầu để so sánh số lượt cloud và độ trễ trên cùng kịch bản Windows. Tác vụ đơn giản có thể đi qua local reflex hoặc Dive Vision khi khả năng và độ tin cậy cho phép, vẫn giữ xác minh trạng thái và quyền thực thi.
- Đánh giá lifecycle model bằng số đo trước/sau và độ trễ tải lại. Có thể kiểm tra độc lập với native tools và hover, nhưng cần đủ bằng chứng về request đang hoạt động trước khi tự unload.
- Hạng mục ưu tiên 8 về bộ nhớ quy trình phụ thuộc postcondition đáng tin cậy. Chỉ mở rộng sau khi kiểm chứng được mục tiêu thật sự hoàn thành, scope đúng, dữ liệu nhạy cảm được loại bỏ và quyền thực thi được giữ nguyên.

Đợt xuất bản ngày 02/01/2027 chỉ bổ sung phân tích vào nhánh PR #3. Đợt này không đưa mã nháp ở mục 8 lên remote, merge, phát hành stable, đổi thiết lập hoặc dừng ứng dụng.

## 8. Mã nháp chưa xuất bản tại máy cũ

**Bảng dưới chỉ là thông tin bàn giao. Mã nháp không nằm trong commit tài liệu. Chưa compile, build hoặc chạy test cho các thay đổi này.**

Mọi đường dẫn rút gọn dưới đây nằm trong `crates/`.

| Nhóm | File chính | Tình trạng và việc còn lại |
| --- | --- | --- |
| Native plan | Mới `buadive-providers/src/native_plan.rs`, `openai_native.rs`. Sửa `byok.rs`, `cli_runners.rs`, `stream_parser.rs`, `dsml.rs`, `lib.rs`, `tests/plan_formats.rs` | Buffer và validate native plan, cache tương thích. `openai_json_compatibility` mặc định false, chưa có UI. Fixture text cũ cần cấu hình tương thích rõ ràng. Rà soát mọi literal `ByokConfig` |
| Live và chẩn đoán | `buadive-providers/src/gemini_live.rs`, `buadive-core/src/network.rs` | Nháp xử lý `IN_PROGRESS`, một lần repair cùng socket, giữ lỗi đã lọc bí mật. Loopback test chưa chạy |
| Playback | `buadive-agent/src/local.rs`, `controller.rs`, `harness.rs` | Nháp chuẩn hóa tiếng Việt, nhận Play/Pause Anh/Việt, `ControllerDecision::GoalSatisfied`, tránh toggle mù. Chưa xác minh fixture/live |
| Hover/slider | `buadive-agent/src/executor.rs`, `buadive-core/src/lib.rs`, `buadive-uia/src/engine/windows.rs` | `hover` chỉ có continuation `set_slider`, dùng `RangeValuePattern`, chưa có coordinate fallback. Kiểm tra hủy, user override, vòng đời `_hover_scope` và hành vi con trỏ |
| Bộ nhớ quy trình | Mới `buadive-agent/src/learned_skills.rs`. Sửa `harness.rs`, `prompt.rs`, `lib.rs`, `buadive-core/src/memory.rs` | Kho `learned-skills.json` có giới hạn, chỉ gợi ý planner, bằng chứng thiên về YouTube. Chưa tổng quát |
| Config/regression | `buadive-core/src/config.rs`, mới `buadive-agent/src/run_trace_tests.rs` | Chưa test. Rà soát tương thích cấu hình và độ bao phủ |

Chưa viết production code cho idle unload model thị giác. `git diff --check` từng sạch, nhưng chưa chứng minh compile hoặc test thành công. Không push toàn bộ nháp như bản sẵn sàng phát hành.

## 9. Tiếp tục ở môi trường khác

1. Lấy nhánh `fix/provider-plan-decoding` của `xcloudx12345/BUADive` và đọc tài liệu này. Dùng mốc `0ed8cab` để đối chiếu các kết luận về code.
2. Chọn phạm vi từ bảng ưu tiên. Không giả định mã nháp ở mục 8 có trên remote hoặc đã sẵn sàng.
3. Khi triển khai, thêm regression cho cả lớp hành vi. Giữ kiểm tra quyền, binding cửa sổ, generation và cancellation.
4. Provider cần fixture cho JSON/SSE đầy đủ và bị cắt, arguments hỏng, response text-only, gọi song song, từ chối tools và Live chỉ có audio. Không dispatch response chưa hợp lệ.
5. Executor cần test trạng thái đã đạt, mất focus, stale control, popup, hủy, người dùng di chuột và hover hết hạn. Fixture thành công cần kiểm chứng tiếp trên Windows thật.
6. Bộ nhớ quy trình cần test sai scope, run thất bại, thiếu postcondition, dữ liệu nhạy cảm, giới hạn kho và xóa bộ nhớ. Model lifecycle cần test inference ngăn unload và tải lại khi có request mới.
7. Khi thay đổi mã đã gom đủ, chạy CI workspace tests và Dive Arena. Dùng workflow `Build Windows installer` cho installer nhánh PR khi cần. Theo dõi đến hết và xác minh checksum artifact. Không chạy workflow phát hành stable để bàn giao phân tích.

### Bằng chứng của bản nền

- CI `53083553547` và installer `53083553562` đã thành công cho `0ed8cab`, cũng được ghi trong PR #3.
- Installer artifact là `18380496080`. SHA-256 của file setup từng xác minh là `be41ce7e9b45771234c9e3ce0e4d7813d2b55bdbac0b64d206c71e0e813bf789`.
- Bản nền có cảnh báo linker `LNK4098`.
- Các kết quả trên áp dụng cho bản nền. Nháp ở mục 8 chưa được compile, test, commit hoặc push.
- Chưa test developer bằng Google key thật, kiểm chứng hover/slider YouTube trực tiếp hoặc đo RAM sau thay đổi.

Tài liệu không kèm API key, config đầy đủ hoặc suy luận nội bộ của model trong trace. Không đổi thiết lập hay dừng process của bản BUADive đang chạy để tạo tài liệu này.
