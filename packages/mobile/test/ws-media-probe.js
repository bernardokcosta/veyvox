const cameraButton = globalThis.document.querySelector('#start');
const captureStatus = globalThis.document.querySelector('#status');
const preview = globalThis.document.querySelector('#preview');

cameraButton.addEventListener('click', async () => {
  let stream;
  try {
    stream = await globalThis.navigator.mediaDevices.getUserMedia({ audio: true, video: true });
    const audio = stream.getAudioTracks()[0];
    const video = stream.getVideoTracks()[0];
    if (audio?.readyState !== 'live' || video?.readyState !== 'live') throw new Error('Missing live tracks');
    preview.srcObject = stream;
    await preview.play();
    if (!preview.videoWidth || !preview.videoHeight) throw new Error('No camera frames');
    captureStatus.textContent = 'Camera and microphone captured';
  } catch (error) {
    captureStatus.textContent = `Capture failed: ${error.name}: ${error.message}`;
  } finally {
    stream?.getTracks().forEach(track => track.stop());
  }
});
