package android.webkit;

/** What a page writes to its console, as {@link WebChromeClient#onConsoleMessage} gets it. */
@android.annotation.Implemented
public class ConsoleMessage {
    public enum MessageLevel { TIP, LOG, WARNING, ERROR, DEBUG }

    private final String message;
    private final String sourceId;
    private final int lineNumber;
    private final MessageLevel level;

    public ConsoleMessage(String message, String sourceId, int lineNumber, MessageLevel msgLevel) {
        this.message = message;
        this.sourceId = sourceId;
        this.lineNumber = lineNumber;
        this.level = msgLevel;
    }

    public MessageLevel messageLevel() { return level; }
    public String message() { return message; }
    public String sourceId() { return sourceId; }
    public int lineNumber() { return lineNumber; }
}
