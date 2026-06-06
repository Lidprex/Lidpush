import {
  isPermissionGranted,
  requestPermission,
  sendNotification,
} from "@tauri-apps/plugin-notification";

let permissionChecked = false;
let lastNotificationTime = 0;
const NOTIFICATION_DEBOUNCE_MS = 2000; 

const APP_NAME = "LidPush";

export async function notify(title: string, body: string) {
  const now = Date.now();
  if (now - lastNotificationTime < NOTIFICATION_DEBOUNCE_MS) {
    console.log("Notification debounced:", title);
    return;
  }
  lastNotificationTime = now;

  try {
    if (permissionChecked) {
      sendNotification({ 
        title: `${APP_NAME} — ${title}`,
        body: body,
        sound: "default",
      });
      return;
    }
    
    let granted = await isPermissionGranted();
    if (!granted) {
      const perm = await requestPermission();
      granted = perm === "granted";
    }
    permissionChecked = true;
    
    if (granted) {
      sendNotification({ 
        title: `${APP_NAME} — ${title}`,
        body: body,
        sound: "default",
      });
    }
  } catch (e) {
    console.warn("Notification failed:", e);
  }
}