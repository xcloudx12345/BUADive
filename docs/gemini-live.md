# Gemini Live and provider plan decoding

## Google AI Studio setup

In Settings, choose the Gemini BYOK provider and enter your Google AI Studio key.
Select Gemini 4 Live or Gemini 3.8 Live. The connection test uses the same Live
WebSocket transport as agent requests. Existing Flash and Flash-Lite choices
continue to use the Gemini REST API. A custom HTTPS gateway retains its REST
adapter behavior. An explicit WebSocket endpoint selects the Live protocol.

The app does not enable billing or change the user's account. Free-tier access,
model availability and rate limits are determined by Google for that key. A
quota or access error is shown to the user. Live requests do not silently switch
to a paid model.

## Transport behavior

The Live planner uses BidiGenerateContent over an encrypted WebSocket, an AUDIO
response modality, and a declared buadive_plan function. Its native function
arguments become the same validated agent decision used by the other providers.
Audio payloads are discarded. The existing local speech recognition and reply
playback settings remain in control of microphone input and spoken replies.
Only the current request's screenshots are sent, converted to JPEG and paired
with its text in an ordered clientContent turn.

Each planning request owns a connection and includes the existing bounded
conversation history. Closing that connection after receiving a plan prevents
late server events from being reused by a later request. Stop drops the socket.
This implementation does not provide a continuous microphone or video stream,
or a resumable long-lived Live session.

The protocol was checked against Google's Live API documentation and Opensky's
app/gemini-wire.js at revision 5a99f75c46dd0f80e3e13f8b35ebadc15e056ae8.

## DeepSeek DSML

Some OpenAI-compatible gateways return DeepSeek v4.1 DSML calls even when asked
for JSON. The decision parser accepts the complete calls, invoke and parameter
envelope, including an empty inspect call and a batch of ordered calls. String
parameters retain their exact text. Non-string parameters must contain valid
JSON. The documented end-of-sentence token is accepted.

An incomplete envelope, duplicate parameter, unknown tool or invalid argument
rejects the entire DSML batch. Embedded argument JSON is never recovered as an
independent action. Streaming waits for the completed response. Existing
authorization and consequential-action checks still run before dispatch.

Regression fixtures reproduce the Downloads switch and list_files plus inspect
responses from the reported trace. WebSocket tests use a loopback server and
synthetic screenshots. They do not use a real API key, microphone or desktop.
